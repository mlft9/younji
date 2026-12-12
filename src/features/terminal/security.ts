/** Échanges de clés hybrides post-quantiques proposés par Younji (`core-ssh::config::KEX`). */
export function isPostQuantumKex(kex: string): boolean {
  return kex.startsWith('mlkem') || kex.startsWith('sntrup');
}
