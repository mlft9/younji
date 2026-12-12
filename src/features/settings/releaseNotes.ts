/**
 * Analyse minimale du Markdown des notes de version (`latest.json`, donc venant du réseau).
 *
 * Volontairement réduite à ce que publient nos notes : titres, listes, paragraphes, `code`,
 * **gras** et liens `[texte](https://…)`. Le résultat est un arbre de données, rendu en
 * éléments React par `ReleaseNotes` : aucun HTML n'est jamais interprété. Tout ce qui n'est pas
 * reconnu reste du texte. Les expressions régulières n'ont pas de quantificateurs imbriqués
 * (temps linéaire), et le cœur tronque déjà les notes à 4 000 caractères.
 */

/** Longueur maximale analysée (filet de sécurité, le cœur tronque déjà). */
const MAX_LEN = 4_000;

export type Inline =
  | { kind: 'text'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'strong'; text: string }
  | { kind: 'link'; text: string; url: string };

export type Block =
  | { kind: 'heading'; content: Inline[] }
  | { kind: 'list'; items: Inline[][] }
  | { kind: 'paragraph'; content: Inline[] };

const HEADING = /^#{1,6}[ \t]+(.*)$/;
const LIST_ITEM = /^[ \t]*[-*+][ \t]+(.*)$/;
const INLINE = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|\[([^\]\n]{1,500})\]\(([^)\s]+)\)/g;

/** N'accepte qu'une adresse https absolue et bien formée ; le cœur revalide de toute façon. */
export function safeHttpsUrl(raw: string): string | null {
  try {
    const url = new URL(raw);
    return url.protocol === 'https:' && url.hostname !== '' ? url.href : null;
  } catch {
    return null;
  }
}

export function parseInline(source: string): Inline[] {
  const out: Inline[] = [];
  let last = 0;
  for (const match of source.matchAll(INLINE)) {
    const index = match.index;
    if (index > last) out.push({ kind: 'text', text: source.slice(last, index) });
    const [whole, code, strong, linkText, linkUrl] = match;
    if (code !== undefined) {
      out.push({ kind: 'code', text: code });
    } else if (strong !== undefined) {
      out.push({ kind: 'strong', text: strong });
    } else if (linkText !== undefined && linkUrl !== undefined) {
      const url = safeHttpsUrl(linkUrl);
      // Schéma refusé (javascript:, file:, http:…) : le lien reste du texte brut.
      out.push(url ? { kind: 'link', text: linkText, url } : { kind: 'text', text: whole });
    }
    last = index + whole.length;
  }
  if (last < source.length) out.push({ kind: 'text', text: source.slice(last) });
  return out;
}

export function parseReleaseNotes(notes: string): Block[] {
  const blocks: Block[] = [];
  let paragraph: string[] = [];
  let list: string[] | null = null;

  const flush = () => {
    if (paragraph.length > 0) {
      blocks.push({ kind: 'paragraph', content: parseInline(paragraph.join(' ')) });
      paragraph = [];
    }
    if (list) {
      blocks.push({ kind: 'list', items: list.map(parseInline) });
      list = null;
    }
  };

  for (const rawLine of notes.slice(0, MAX_LEN).split(/\r?\n/)) {
    const line = rawLine.trimEnd();
    if (line.trim() === '') {
      flush();
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      flush();
      blocks.push({ kind: 'heading', content: parseInline(heading[1] ?? '') });
      continue;
    }
    const item = LIST_ITEM.exec(line);
    if (item) {
      if (paragraph.length > 0) flush();
      list ??= [];
      list.push(item[1] ?? '');
      continue;
    }
    if (list && /^[ \t]/.test(line) && list.length > 0) {
      // Suite indentée de l'élément de liste précédent.
      list[list.length - 1] = `${list[list.length - 1] ?? ''} ${line.trim()}`;
      continue;
    }
    if (list) flush();
    paragraph.push(line.trim());
  }
  flush();
  return blocks;
}
