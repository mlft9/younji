import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';

import { Badge } from './badge';
import { Card, CardDescription, CardHeader, CardTitle } from './card';
import { Switch } from './switch';
import { type TabItem, Tabs } from './tabs';

describe('Badge', () => {
  it('affiche son texte avec la variante demandée', () => {
    render(<Badge variant="success">Vérifiée</Badge>);
    const badge = screen.getByText('Vérifiée');
    expect(badge).toHaveAttribute('data-slot', 'badge');
    expect(badge.className).toContain('text-success');
  });
});

describe('Card', () => {
  it('rend un titre de niveau 3 et sa description', () => {
    render(
      <Card>
        <CardHeader>
          <CardTitle>Sécurité</CardTitle>
          <CardDescription>Protection du coffre</CardDescription>
        </CardHeader>
      </Card>,
    );
    expect(screen.getByRole('heading', { level: 3, name: 'Sécurité' })).toBeInTheDocument();
    expect(screen.getByText('Protection du coffre')).toBeInTheDocument();
  });
});

describe('Switch', () => {
  function Controlled({ onChange }: { onChange?: (value: boolean) => void }) {
    const [checked, setChecked] = useState(false);
    return (
      <Switch
        aria-label="Windows Hello"
        checked={checked}
        onCheckedChange={(value) => {
          setChecked(value);
          onChange?.(value);
        }}
      />
    );
  }

  it('expose le rôle switch et bascule au clic et au clavier', async () => {
    const user = userEvent.setup();
    render(<Controlled />);
    const toggle = screen.getByRole('switch', { name: 'Windows Hello' });
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    await user.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    toggle.focus();
    await user.keyboard(' ');
    expect(toggle).toHaveAttribute('aria-checked', 'false');
  });

  it("reste à l'état fourni si l'appelant refuse le changement", async () => {
    const user = userEvent.setup();
    const refuse = vi.fn();
    render(<Switch aria-label="Option" checked={false} onCheckedChange={refuse} />);
    await user.click(screen.getByRole('switch', { name: 'Option' }));
    expect(refuse).toHaveBeenCalledWith(true);
    expect(screen.getByRole('switch', { name: 'Option' })).toHaveAttribute('aria-checked', 'false');
  });

  it('ne réagit pas quand il est désactivé', async () => {
    const user = userEvent.setup();
    const change = vi.fn();
    render(<Switch aria-label="Option" checked={false} onCheckedChange={change} disabled />);
    await user.click(screen.getByRole('switch', { name: 'Option' }));
    expect(change).not.toHaveBeenCalled();
  });
});

describe('Tabs', () => {
  type Section = 'general' | 'security' | 'about';
  const ITEMS: readonly TabItem<Section>[] = [
    { value: 'general', label: 'Général' },
    { value: 'security', label: 'Sécurité' },
    { value: 'about', label: 'À propos' },
  ];

  function Harness({ orientation = 'horizontal' }: { orientation?: 'horizontal' | 'vertical' }) {
    const [value, setValue] = useState<Section>('general');
    return (
      <Tabs
        items={ITEMS}
        value={value}
        onValueChange={setValue}
        label="Paramètres"
        orientation={orientation}
      >
        <p>Panneau {value}</p>
      </Tabs>
    );
  }

  it('relie la liste, les onglets et le panneau', () => {
    render(<Harness orientation="vertical" />);
    const list = screen.getByRole('tablist', { name: 'Paramètres' });
    expect(list).toHaveAttribute('aria-orientation', 'vertical');
    const selected = screen.getByRole('tab', { name: 'Général' });
    expect(selected).toHaveAttribute('aria-selected', 'true');
    expect(selected).toHaveAttribute('tabindex', '0');
    expect(screen.getByRole('tab', { name: 'Sécurité' })).toHaveAttribute('tabindex', '-1');
    expect(screen.getByRole('tabpanel', { name: 'Général' })).toHaveTextContent('Panneau general');
  });

  it('se parcourt aux flèches verticales, avec retour au début', async () => {
    const user = userEvent.setup();
    render(<Harness orientation="vertical" />);
    screen.getByRole('tab', { name: 'Général' }).focus();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('tab', { name: 'Sécurité' })).toHaveFocus();
    expect(screen.getByRole('tabpanel')).toHaveTextContent('Panneau security');
    await user.keyboard('{ArrowDown}{ArrowDown}');
    expect(screen.getByRole('tab', { name: 'Général' })).toHaveFocus();
    await user.keyboard('{End}');
    expect(screen.getByRole('tab', { name: 'À propos' })).toHaveAttribute('aria-selected', 'true');
    await user.keyboard('{Home}');
    expect(screen.getByRole('tab', { name: 'Général' })).toHaveAttribute('aria-selected', 'true');
  });

  it('utilise les flèches gauche et droite en horizontal', async () => {
    const user = userEvent.setup();
    render(<Harness />);
    screen.getByRole('tab', { name: 'Général' }).focus();
    await user.keyboard('{ArrowLeft}');
    expect(screen.getByRole('tab', { name: 'À propos' })).toHaveFocus();
    await user.click(screen.getByRole('tab', { name: 'Sécurité' }));
    expect(screen.getByRole('tabpanel')).toHaveTextContent('Panneau security');
  });
});
