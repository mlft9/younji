import { type KeyboardEvent, type ReactNode, useId, useRef } from 'react';

import { cn } from '@/lib/utils';

export interface TabItem<T extends string> {
  value: T;
  label: string;
  icon?: ReactNode;
}

interface TabsProps<T extends string> {
  items: readonly TabItem<T>[];
  value: T;
  onValueChange: (value: T) => void;
  /** Nom accessible de la liste d'onglets. */
  label: string;
  orientation?: 'horizontal' | 'vertical';
  /** Contenu du panneau de l'onglet actif. */
  children: ReactNode;
  className?: string;
}

/**
 * Onglets accessibles (motif WAI-ARIA « tabs », activation automatique) : flèches pour passer
 * d'un onglet à l'autre, Origine et Fin pour le premier et le dernier, focus itinérant.
 * Prévu pour les Paramètres découpés en onglets verticaux (étape 13bis, R3).
 */
function Tabs<T extends string>({
  items,
  value,
  onValueChange,
  label,
  orientation = 'horizontal',
  children,
  className,
}: TabsProps<T>) {
  const baseId = useId();
  const refs = useRef(new Map<T, HTMLButtonElement>());
  const vertical = orientation === 'vertical';

  function focusAt(index: number) {
    const item = items[(index + items.length) % items.length];
    if (!item) return;
    onValueChange(item.value);
    refs.current.get(item.value)?.focus();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const current = items.findIndex((item) => item.value === value);
    const previous = vertical ? 'ArrowUp' : 'ArrowLeft';
    const next = vertical ? 'ArrowDown' : 'ArrowRight';
    if (event.key === previous) focusAt(current - 1);
    else if (event.key === next) focusAt(current + 1);
    else if (event.key === 'Home') focusAt(0);
    else if (event.key === 'End') focusAt(items.length - 1);
    else return;
    event.preventDefault();
  }

  const tabId = (item: T) => `${baseId}-tab-${item}`;
  const panelId = `${baseId}-panel`;

  return (
    <div className={cn('flex gap-6', vertical ? 'flex-row' : 'flex-col', className)}>
      <div
        role="tablist"
        aria-label={label}
        aria-orientation={orientation}
        onKeyDown={onKeyDown}
        className={cn('flex shrink-0 gap-1', vertical ? 'w-52 flex-col' : 'flex-row border-b pb-1')}
      >
        {items.map((item) => {
          const selected = item.value === value;
          return (
            <button
              key={item.value}
              ref={(node) => {
                if (node) refs.current.set(item.value, node);
                else refs.current.delete(item.value);
              }}
              type="button"
              role="tab"
              id={tabId(item.value)}
              aria-selected={selected}
              aria-controls={panelId}
              tabIndex={selected ? 0 : -1}
              onClick={() => {
                onValueChange(item.value);
              }}
              className={cn(
                'flex h-9 items-center gap-2.5 rounded-lg px-3 text-sm whitespace-nowrap outline-none transition-colors',
                'focus-visible:ring-[3px] focus-visible:ring-ring/50 [&_svg]:size-4 [&_svg]:shrink-0',
                selected
                  ? 'bg-accent font-semibold text-accent-foreground'
                  : 'text-muted-foreground hover:bg-accent/60 hover:text-foreground',
              )}
            >
              {item.icon}
              {item.label}
            </button>
          );
        })}
      </div>
      <div
        role="tabpanel"
        id={panelId}
        aria-labelledby={tabId(value)}
        tabIndex={0}
        className="min-w-0 flex-1 outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
      >
        {children}
      </div>
    </div>
  );
}

export { Tabs };
