/** Empreinte SHA-256 lisible : octets en majuscules séparés par « : » (format de mstsc). */
export function formatFingerprint(sha256: string): string {
  return (sha256.toUpperCase().match(/[0-9A-F]{2}/g) ?? []).join(':');
}
