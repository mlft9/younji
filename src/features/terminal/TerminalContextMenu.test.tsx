import { fireEvent, render, screen } from '@testing-library/react';

import { TerminalContextMenu } from './TerminalContextMenu';

function setup() {
  const props = {
    x: 10,
    y: 10,
    canCopy: false,
    onCopy: vi.fn(),
    onPaste: vi.fn(),
    onSearch: vi.fn(),
    onClose: vi.fn(),
    onDismiss: vi.fn(),
  };
  render(<TerminalContextMenu {...props} />);
  return props;
}

describe('TerminalContextMenu', () => {
  it('ferme le menu puis colle', () => {
    const props = setup();
    fireEvent.click(screen.getByRole('menuitem', { name: /Coller/ }));
    expect(props.onClose).toHaveBeenCalledTimes(1);
    expect(props.onPaste).toHaveBeenCalledTimes(1);
  });

  it('Échap rend la main au terminal (onDismiss), pas un simple onClose', () => {
    const props = setup();
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
    expect(props.onDismiss).toHaveBeenCalledTimes(1);
    expect(props.onClose).not.toHaveBeenCalled();
  });

  it('un clic ailleurs ferme sans reprendre le focus', () => {
    const props = setup();
    fireEvent.mouseDown(document.body);
    expect(props.onClose).toHaveBeenCalledTimes(1);
    expect(props.onDismiss).not.toHaveBeenCalled();
  });
});
