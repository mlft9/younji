// Session RDP intégrée (RDP-03) : affichage dans un canvas, saisie clavier / souris, taille du
// bureau. Toutes les données venant du cœur (images, tailles) sont revérifiées avant usage.
// Le presse-papiers n'est jamais lu ni écrit ici : le cœur s'en charge (RDP-04).

import {
  rdpNativeCertificateDecision,
  rdpNativeClipboardSync,
  rdpNativeClose,
  rdpNativeInput,
  rdpNativeOpen,
  rdpNativeFrameAck,
  rdpNativeResize,
  toAppError,
} from '@/lib/ipc';
import type { EntryId, RdpEvent, RdpInput, RdpSessionId } from '@/lib/types';
import { type RdpTabState, type SessionTab, useSessions } from '@/stores/sessions';

import { CTRL_ALT_DEL, scancodeOf } from './keyboard';

/** En-tête d'une région d'image : `x, y, largeur, hauteur` (u16 LE). */
const FRAME_HEADER_LEN = 8;
/** Événements d'entrée par appel au plus (borne du cœur). */
const MAX_BATCH = 128;
/** Octets d'image acquittés par lot (bien en dessous du seuil de blocage du cœur, 64 Mio). */
const FRAME_ACK_BATCH = 1024 * 1024;
/** Bornes du bureau distant (MS-RDPEDISP). */
export const MIN_DESKTOP = 200;
export const MAX_DESKTOP = 8192;
/** Rotation maximale de la molette par événement (unités de 120 par cran). */
const MAX_WHEEL = 1200;

/** Taille acceptée par le serveur : bornée, largeur paire (MS-RDPEDISP). */
export function desktopSize(width: number, height: number): { width: number; height: number } {
  const clamp = (value: number) =>
    Math.min(MAX_DESKTOP, Math.max(MIN_DESKTOP, Math.floor(Number.isFinite(value) ? value : 0)));
  const w = clamp(width);
  return { width: w % 2 === 0 ? w : w - 1, height: clamp(height) };
}

/** Région d'image décodée, ou `null` si les données sont incohérentes. */
export function parseFrame(
  buffer: ArrayBuffer,
  desktop: { width: number; height: number } | null,
): {
  x: number;
  y: number;
  width: number;
  height: number;
  pixels: Uint8ClampedArray<ArrayBuffer>;
} | null {
  if (!desktop || buffer.byteLength < FRAME_HEADER_LEN) return null;
  const view = new DataView(buffer);
  const x = view.getUint16(0, true);
  const y = view.getUint16(2, true);
  const width = view.getUint16(4, true);
  const height = view.getUint16(6, true);
  const length = width * height * 4;
  if (
    width === 0 ||
    height === 0 ||
    buffer.byteLength !== FRAME_HEADER_LEN + length ||
    x + width > desktop.width ||
    y + height > desktop.height
  ) {
    return null;
  }
  return { x, y, width, height, pixels: new Uint8ClampedArray(buffer, FRAME_HEADER_LEN, length) };
}

const BUTTONS: Readonly<Record<number, 'left' | 'middle' | 'right' | 'x1' | 'x2'>> = {
  0: 'left',
  1: 'middle',
  2: 'right',
  3: 'x1',
  4: 'x2',
};

function wheelRotation(delta: number, mode: number): number {
  // Lignes ou pages : un cran par unité ; pixels : environ 100 par cran.
  const notches = mode === 0 ? delta / 100 : delta;
  return Math.max(-MAX_WHEEL, Math.min(MAX_WHEEL, Math.round(notches * 120)));
}

export class RdpSession {
  /** Canvas de la session, créé une fois et inséré dans le panneau qui l'affiche. */
  readonly canvas: HTMLCanvasElement;
  private readonly context: CanvasRenderingContext2D | null;
  private sessionId: RdpSessionId | null = null;
  private opening: Promise<void> | null = null;
  private desktop: { width: number; height: number } | null = null;
  /** Octets d'image dessinés, pas encore acquittés. */
  private pendingAck = 0;
  private queue: RdpInput[] = [];
  private flushScheduled = false;
  private sending: Promise<void> = Promise.resolve();
  private disposed = false;
  private readonly abort = new AbortController();

  constructor(private readonly tabId: string) {
    this.canvas = document.createElement('canvas');
    this.canvas.tabIndex = 0;
    this.canvas.className = 'block max-h-full max-w-full outline-none';
    this.context = this.canvas.getContext('2d', { alpha: false });
    this.listen();
  }

  /** Vrai une fois l'ouverture demandée (pour ne l'appeler qu'une fois). */
  get started(): boolean {
    return this.opening !== null;
  }

  private tab(): SessionTab | undefined {
    return useSessions.getState().tabs.find((t) => t.id === this.tabId);
  }

  private update(patch: Partial<Omit<SessionTab, 'id'>>, rdp?: Partial<RdpTabState>): void {
    const current = this.tab();
    if (!current) return;
    useSessions.getState().update(this.tabId, {
      ...patch,
      ...(rdp && current.rdp ? { rdp: { ...current.rdp, ...rdp } } : {}),
    });
  }

  /**
   * Ouvre la session vers un hôte du carnet. `password` : saisi dans l'onglet quand le coffre
   * n'en a aucun ; transmis une seule fois au cœur, jamais conservé ici.
   */
  open(
    hostId: EntryId,
    width: number,
    height: number,
    keyboardLayout: number,
    password?: string,
  ): Promise<void> {
    if (this.opening) return this.opening;
    const size = desktopSize(width, height);
    this.update({ status: 'connecting', errorCode: null });
    this.opening = rdpNativeOpen(
      { hostId, ...size, keyboardLayout, ...(password === undefined ? {} : { password }) },
      {
        onEvent: (event) => {
          this.onEvent(event);
        },
        onFrame: (data) => {
          this.onFrame(data);
        },
      },
    ).then(
      (id) => {
        if (this.disposed) {
          void rdpNativeClose(id).catch(() => undefined);
          return;
        }
        // La session a pu se terminer avant la réponse (moteur arrêté) : rien à garder.
        if (this.tab()?.status !== 'disconnected') this.sessionId = id;
      },
      (error: unknown) => {
        this.update({ status: 'disconnected', errorCode: toAppError(error).code });
      },
    );
    return this.opening;
  }

  private onEvent(event: RdpEvent): void {
    if (this.disposed) return;
    switch (event.type) {
      case 'stage':
        this.update({ status: event.stage === 'authenticating' ? 'authenticating' : 'connecting' });
        break;
      case 'certificateUnknown':
        this.update(
          { status: 'hostKey' },
          { pendingCertificate: { sha256: event.sha256, endpoint: event.endpoint } },
        );
        break;
      case 'certificateChanged':
        this.update(
          { status: 'blocked' },
          {
            pendingCertificate: null,
            certificateChange: {
              sha256: event.presented,
              expected: event.expected,
              endpoint: event.endpoint,
            },
          },
        );
        break;
      case 'connected': {
        const size = { width: event.width, height: event.height };
        if (
          !Number.isInteger(size.width) ||
          !Number.isInteger(size.height) ||
          size.width < MIN_DESKTOP ||
          size.height < MIN_DESKTOP ||
          size.width > MAX_DESKTOP ||
          size.height > MAX_DESKTOP
        ) {
          return;
        }
        this.desktop = size;
        if (this.canvas.width !== size.width || this.canvas.height !== size.height) {
          this.canvas.width = size.width;
          this.canvas.height = size.height;
        }
        this.update(
          { status: 'connected', errorCode: null },
          { desktop: size, pendingCertificate: null },
        );
        break;
      }
      case 'ended': {
        this.sessionId = null;
        this.desktop = null;
        this.queue = [];
        // Un certificat modifié garde son alerte (statut `blocked`).
        if (this.tab()?.status === 'blocked') {
          this.update({}, { pendingCertificate: null });
        } else {
          this.update(
            { status: 'disconnected', errorCode: event.code },
            { pendingCertificate: null, desktop: null },
          );
        }
        break;
      }
    }
  }

  private onFrame(data: ArrayBuffer): void {
    if (this.disposed) return;
    const frame = this.context ? parseFrame(data, this.desktop) : null;
    if (frame && this.context) {
      this.context.putImageData(
        new ImageData(frame.pixels, frame.width, frame.height),
        frame.x,
        frame.y,
      );
    }
    // Acquitte même une région ignorée : sinon le rendu resterait bloqué.
    this.pendingAck += data.byteLength;
    if (this.pendingAck >= FRAME_ACK_BATCH) this.flushAck();
  }

  private flushAck(): void {
    if (this.sessionId === null || this.pendingAck === 0) return;
    const bytes = this.pendingAck;
    this.pendingAck = 0;
    void rdpNativeFrameAck(this.sessionId, bytes).catch(() => undefined);
  }

  /** Décision de l'utilisateur sur un certificat inconnu. */
  async answerCertificate(accept: boolean): Promise<void> {
    const pending = this.tab()?.rdp?.pendingCertificate ?? null;
    this.update(
      { status: accept ? 'connecting' : 'disconnected', errorCode: null },
      { pendingCertificate: null },
    );
    await this.opening;
    if (this.sessionId === null) return;
    try {
      await rdpNativeCertificateDecision(this.sessionId, accept);
    } catch (error) {
      const code = toAppError(error).code;
      // Confirmation native déjà affichée ou refusée à l'instant (ADR-061) : le certificat
      // reste en attente, la décision peut être redonnée.
      if (code === 'ssh.host_key_confirm_busy' && pending) {
        this.update({ status: 'hostKey', errorCode: code }, { pendingCertificate: pending });
        return;
      }
      this.update({ status: 'disconnected', errorCode: code });
    }
  }

  /** Nouvelle taille souhaitée (zone d'affichage redimensionnée). */
  resize(width: number, height: number): void {
    if (this.sessionId === null || !this.desktop) return;
    const size = desktopSize(width, height);
    if (size.width === this.desktop.width && size.height === this.desktop.height) return;
    void rdpNativeResize(this.sessionId, size.width, size.height).catch(() => undefined);
  }

  /** Envoie Ctrl+Alt+Suppr (non capturable au clavier depuis la page). */
  sendCtrlAltDel(): void {
    for (const key of CTRL_ALT_DEL) this.push({ type: 'key', ...key, pressed: true });
    for (const key of [...CTRL_ALT_DEL].reverse()) {
      this.push({ type: 'key', ...key, pressed: false });
    }
    this.canvas.focus();
  }

  private push(event: RdpInput): void {
    if (this.sessionId === null || !this.desktop) return;
    const last = this.queue.at(-1);
    // Seule la dernière position du pointeur compte entre deux envois.
    if (event.type === 'mouseMove' && last?.type === 'mouseMove') {
      this.queue[this.queue.length - 1] = event;
    } else {
      this.queue.push(event);
    }
    if (!this.flushScheduled) {
      this.flushScheduled = true;
      setTimeout(() => {
        this.flush();
      }, 0);
    }
  }

  private flush(): void {
    this.flushScheduled = false;
    const id = this.sessionId;
    const events = this.queue;
    this.queue = [];
    if (id === null || events.length === 0) return;
    for (let start = 0; start < events.length; start += MAX_BATCH) {
      const batch = events.slice(start, start + MAX_BATCH);
      // Envois enchaînés : l'ordre des touches est conservé.
      this.sending = this.sending.then(() => rdpNativeInput(id, batch)).catch(() => undefined);
    }
  }

  private position(event: MouseEvent): { x: number; y: number } | null {
    if (!this.desktop) return null;
    const rect = this.canvas.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return null;
    const x = Math.floor(((event.clientX - rect.left) * this.desktop.width) / rect.width);
    const y = Math.floor(((event.clientY - rect.top) * this.desktop.height) / rect.height);
    return {
      x: Math.max(0, Math.min(this.desktop.width - 1, x)),
      y: Math.max(0, Math.min(this.desktop.height - 1, y)),
    };
  }

  private listen(): void {
    const { signal } = this.abort;
    const key = (pressed: boolean) => (event: KeyboardEvent) => {
      const scancode = scancodeOf(event.code);
      if (!scancode) return;
      event.preventDefault();
      event.stopPropagation();
      this.push({ type: 'key', ...scancode, pressed });
    };
    this.canvas.addEventListener('keydown', key(true), { signal });
    this.canvas.addEventListener('keyup', key(false), { signal });
    this.canvas.addEventListener(
      'mousemove',
      (event) => {
        const position = this.position(event);
        if (position) this.push({ type: 'mouseMove', ...position });
      },
      { signal },
    );
    const button = (pressed: boolean) => (event: MouseEvent) => {
      const name = BUTTONS[event.button];
      const position = this.position(event);
      if (!name || !position) return;
      event.preventDefault();
      if (pressed) this.canvas.focus();
      this.push({ type: 'mouseMove', ...position });
      this.push({ type: 'mouseButton', button: name, pressed });
    };
    this.canvas.addEventListener('mousedown', button(true), { signal });
    this.canvas.addEventListener('mouseup', button(false), { signal });
    this.canvas.addEventListener(
      'contextmenu',
      (event) => {
        event.preventDefault();
      },
      { signal },
    );
    this.canvas.addEventListener(
      'wheel',
      (event) => {
        event.preventDefault();
        const vertical = wheelRotation(-event.deltaY, event.deltaMode);
        const horizontal = wheelRotation(event.deltaX, event.deltaMode);
        if (vertical !== 0) this.push({ type: 'wheel', delta: vertical, horizontal: false });
        if (horizontal !== 0) this.push({ type: 'wheel', delta: horizontal, horizontal: true });
      },
      { signal, passive: false },
    );
    // Perte du focus : rien ne doit rester enfoncé sur le serveur.
    this.canvas.addEventListener(
      'blur',
      () => {
        this.push({ type: 'releaseAll' });
      },
      { signal },
    );
    // Retour dans l'onglet : le texte copié localement est proposé au serveur (par le cœur).
    this.canvas.addEventListener(
      'focus',
      () => {
        if (this.sessionId !== null && this.desktop) {
          void rdpNativeClipboardSync(this.sessionId).catch(() => undefined);
        }
      },
      { signal },
    );
  }

  /** Ferme la session et libère le canvas. */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.abort.abort();
    this.canvas.remove();
    if (this.sessionId !== null) void rdpNativeClose(this.sessionId).catch(() => undefined);
    this.sessionId = null;
  }
}

const registry = new Map<string, RdpSession>();

/** Session RDP d'un onglet (créée au premier appel). */
export function rdpSession(tabId: string): RdpSession {
  let session = registry.get(tabId);
  if (!session) {
    session = new RdpSession(tabId);
    registry.set(tabId, session);
  }
  return session;
}

/** Ferme et oublie la session RDP d'un onglet, s'il y en a une. */
export function disposeRdpSession(tabId: string): void {
  registry.get(tabId)?.dispose();
  registry.delete(tabId);
}
