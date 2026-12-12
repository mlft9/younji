import { cva, type VariantProps } from 'class-variance-authority';
import type * as React from 'react';

import { cn } from '@/lib/utils';

/**
 * Pastille d'état (identité Aurore). Les variantes de sécurité se distinguent aussi par la
 * luminosité, pas seulement par la teinte : « vérifié », « à confirmer » et « refusé » restent
 * lisibles pour une personne qui confond les couleurs.
 */
const badgeVariants = cva(
  "inline-flex shrink-0 items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-semibold whitespace-nowrap [&_svg]:pointer-events-none [&_svg:not([class*='size-'])]:size-3.5 [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        neutral: 'bg-secondary text-secondary-foreground',
        info: 'bg-accent text-accent-foreground',
        success: 'bg-secondary text-success',
        warning: 'bg-secondary text-warning',
        danger: 'bg-destructive text-destructive-foreground',
        outline: 'border text-muted-foreground',
      },
    },
    defaultVariants: { variant: 'neutral' },
  },
);

function Badge({
  className,
  variant,
  ...props
}: React.ComponentProps<'span'> & VariantProps<typeof badgeVariants>) {
  return (
    <span data-slot="badge" className={cn(badgeVariants({ variant, className }))} {...props} />
  );
}

export { Badge, badgeVariants };
