//! Traduction des événements d'entrée de Younji en événements RDP (`ironrdp-input`).
//!
//! La base d'état d'IronRDP n'émet un événement que lors d'un changement réel (touche déjà
//! enfoncée, bouton déjà relâché…), ce qui évite les répétitions incohérentes.

use ironrdp_input::{Database, MouseButton, MousePosition, Operation, Scancode, WheelRotations};
use ironrdp_pdu::input::fast_path::FastPathInputEvent;
use rdp_protocol::{InputEvent, MouseButton as Button};

/// Convertit un lot d'événements, avec des coordonnées ramenées dans le bureau courant.
pub fn translate(
    database: &mut Database,
    events: &[InputEvent],
    desktop: (u16, u16),
) -> Vec<FastPathInputEvent> {
    let mut out = Vec::new();
    let mut operations = Vec::with_capacity(events.len());
    for event in events {
        match *event {
            InputEvent::ReleaseAll => {
                out.extend(database.apply(operations.drain(..)));
                out.extend(database.release_all());
            }
            other => operations.push(operation(other, desktop)),
        }
    }
    out.extend(database.apply(operations));
    out
}

fn operation(event: InputEvent, (width, height): (u16, u16)) -> Operation {
    match event {
        InputEvent::Key {
            scancode,
            extended,
            pressed,
        } => {
            let code = Scancode::from_u8(extended, scancode);
            if pressed {
                Operation::KeyPressed(code)
            } else {
                Operation::KeyReleased(code)
            }
        }
        InputEvent::MouseMove { x, y } => Operation::MouseMove(MousePosition {
            x: x.min(width.saturating_sub(1)),
            y: y.min(height.saturating_sub(1)),
        }),
        InputEvent::MouseButton { button, pressed } => {
            let button = match button {
                Button::Left => MouseButton::Left,
                Button::Right => MouseButton::Right,
                Button::Middle => MouseButton::Middle,
                Button::X1 => MouseButton::X1,
                Button::X2 => MouseButton::X2,
            };
            if pressed {
                Operation::MouseButtonPressed(button)
            } else {
                Operation::MouseButtonReleased(button)
            }
        }
        InputEvent::Wheel { delta, horizontal } => Operation::WheelRotations(WheelRotations {
            is_vertical: !horizontal,
            rotation_units: delta,
        }),
        // Traité par `translate` (relâche tout l'état connu).
        InputEvent::ReleaseAll => Operation::MouseMove(MousePosition { x: 0, y: 0 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_buttons_are_emitted_once_and_released_on_blur() {
        let mut db = Database::new();
        let a = InputEvent::Key {
            scancode: 0x10,
            extended: false,
            pressed: true,
        };
        assert_eq!(translate(&mut db, &[a], (800, 600)).len(), 1);
        // Touche maintenue (autorépétition) : IronRDP la renvoie, sans
        // jamais dépasser un relâchement suivi d'un appui.
        let again = translate(&mut db, &[a], (800, 600));
        assert!(again.len() <= 2);
        let click = InputEvent::MouseButton {
            button: Button::Left,
            pressed: true,
        };
        assert_eq!(translate(&mut db, &[click], (800, 600)).len(), 1);
        // La perte du focus relâche la touche et le bouton.
        let released = translate(&mut db, &[InputEvent::ReleaseAll], (800, 600));
        assert_eq!(released.len(), 2);
        assert!(translate(&mut db, &[InputEvent::ReleaseAll], (800, 600)).is_empty());
    }

    #[test]
    fn pointer_is_clamped_to_the_desktop() {
        let mut db = Database::new();
        translate(
            &mut db,
            &[InputEvent::MouseMove { x: 5000, y: 5000 }],
            (800, 600),
        );
        assert_eq!(db.mouse_position(), MousePosition { x: 799, y: 599 });
    }
}
