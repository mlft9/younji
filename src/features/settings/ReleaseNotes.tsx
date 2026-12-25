import { openExternalUrl } from '@/lib/ipc';

import { type Inline, parseReleaseNotes } from './parseReleaseNotes';

function InlineContent({ content }: { content: Inline[] }) {
  return content.map((part, index) => {
    switch (part.kind) {
      case 'code':
        return (
          <code key={index} className="rounded bg-muted px-1 font-mono text-[0.95em]">
            {part.text}
          </code>
        );
      case 'strong':
        return (
          <strong key={index} className="font-semibold text-foreground">
            {part.text}
          </strong>
        );
      case 'link':
        // Pas de <a href> : l'ouverture passe toujours par le cœur et sa confirmation
        // native (ADR-051), qui montre l'adresse réelle quel que soit le texte affiché.
        return (
          <button
            key={index}
            type="button"
            title={part.url}
            className="cursor-pointer text-primary underline underline-offset-2"
            onClick={() => void openExternalUrl(part.url).catch(() => undefined)}
          >
            {part.text}
          </button>
        );
      default:
        return part.text;
    }
  });
}

/**
 * Notes de version formatées. Elles viennent du serveur de mises à jour : rendu en éléments
 * React uniquement (aucun HTML interprété), voir `parseReleaseNotes.ts`.
 */
export function ReleaseNotes({ notes }: { notes: string }) {
  const blocks = parseReleaseNotes(notes);
  return (
    <div className="flex max-h-40 flex-col gap-1.5 overflow-auto text-xs text-muted-foreground">
      {blocks.map((block, index) => {
        if (block.kind === 'heading') {
          return (
            <h3 key={index} className="mt-1 text-xs font-semibold text-foreground first:mt-0">
              <InlineContent content={block.content} />
            </h3>
          );
        }
        if (block.kind === 'list') {
          return (
            <ul key={index} className="flex list-disc flex-col gap-1 pl-4">
              {block.items.map((item, itemIndex) => (
                <li key={itemIndex}>
                  <InlineContent content={item} />
                </li>
              ))}
            </ul>
          );
        }
        return (
          <p key={index}>
            <InlineContent content={block.content} />
          </p>
        );
      })}
    </div>
  );
}
