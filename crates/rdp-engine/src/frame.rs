//! Régions modifiées de l'image : regroupement puis extraction en RGBA, découpées en bandes
//! pour qu'aucun message ne dépasse [`MAX_FRAME_BYTES`].

use rdp_protocol::EngineMessage;

/// Taille maximale des pixels d'un message de région (bien en deçà de `MAX_MESSAGE_LEN`).
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
/// Au-delà de ce nombre de régions en attente, on envoie leur rectangle englobant.
const MAX_PENDING: usize = 32;

/// Rectangle (bornes exclusives à droite et en bas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}

impl Rect {
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn clamp(self, width: u16, height: u16) -> Option<Self> {
        let rect = Self {
            left: self.left.min(width),
            top: self.top.min(height),
            right: self.right.min(width),
            bottom: self.bottom.min(height),
        };
        (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
    }
}

/// Régions modifiées en attente d'envoi.
#[derive(Debug, Default)]
pub struct Damage {
    pending: Vec<Rect>,
}

impl Damage {
    /// Ajoute une région (bornes incluses, comme `InclusiveRectangle` d'IronRDP).
    pub fn add_inclusive(&mut self, left: u16, top: u16, right: u16, bottom: u16) {
        let rect = Rect {
            left,
            top,
            right: right.saturating_add(1),
            bottom: bottom.saturating_add(1),
        };
        if self.pending.len() >= MAX_PENDING {
            let all = self.pending.drain(..).fold(rect, Rect::union);
            self.pending.push(all);
        } else {
            self.pending.push(rect);
        }
    }

    /// Toute l'image est à renvoyer (connexion, réactivation).
    pub fn add_all(&mut self, width: u16, height: u16) {
        self.pending.clear();
        self.pending.push(Rect {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        });
    }

    /// Vrai si rien n'est en attente.
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Extrait les régions en attente de l'image (`stride` octets par ligne, RGBA).
    pub fn take_frames(
        &mut self,
        data: &[u8],
        stride: usize,
        width: u16,
        height: u16,
    ) -> Vec<EngineMessage> {
        let mut out = Vec::new();
        for rect in self.pending.drain(..) {
            let Some(rect) = rect.clamp(width, height) else {
                continue;
            };
            let rect_width = rect.right - rect.left;
            let row_bytes = usize::from(rect_width) * 4;
            let rows_per_band =
                (MAX_FRAME_BYTES / row_bytes.max(1)).clamp(1, usize::from(u16::MAX));
            let mut top = rect.top;
            while top < rect.bottom {
                let band = u16::try_from(rows_per_band)
                    .unwrap_or(u16::MAX)
                    .min(rect.bottom - top);
                let mut rgba = Vec::with_capacity(row_bytes * usize::from(band));
                for y in top..top + band {
                    let start = usize::from(y) * stride + usize::from(rect.left) * 4;
                    let Some(row) = data.get(start..start + row_bytes) else {
                        return out;
                    };
                    rgba.extend_from_slice(row);
                }
                // Opacité forcée : le canal alpha d'IronRDP n'est pas significatif.
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    pixel[3] = 0xFF;
                }
                out.push(EngineMessage::Frame {
                    x: rect.left,
                    y: top,
                    width: rect_width,
                    height: band,
                    rgba,
                });
                top += band;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u16, height: u16) -> Vec<u8> {
        (0..usize::from(width) * usize::from(height) * 4)
            .map(|i| (i % 251) as u8)
            .collect()
    }

    #[test]
    fn a_region_is_extracted_row_by_row() {
        let data = image(10, 10);
        let mut damage = Damage::default();
        damage.add_inclusive(2, 3, 4, 4);
        let frames = damage.take_frames(&data, 40, 10, 10);
        assert_eq!(frames.len(), 1);
        let EngineMessage::Frame {
            x,
            y,
            width,
            height,
            rgba,
        } = &frames[0]
        else {
            unreachable!()
        };
        assert_eq!((*x, *y, *width, *height), (2, 3, 3, 2));
        assert_eq!(&rgba[..3], &data[3 * 40 + 8..3 * 40 + 11]);
        assert_eq!(rgba[3], 0xFF);
        assert!(damage.is_empty());
    }

    #[test]
    fn out_of_bounds_regions_are_clamped_or_dropped() {
        let data = image(10, 10);
        let mut damage = Damage::default();
        damage.add_inclusive(8, 8, 50, 50);
        damage.add_inclusive(20, 20, 30, 30);
        let frames = damage.take_frames(&data, 40, 10, 10);
        assert_eq!(frames.len(), 1);
        assert!(matches!(
            frames[0],
            EngineMessage::Frame {
                width: 2,
                height: 2,
                ..
            }
        ));
    }

    #[test]
    fn many_regions_are_merged_and_large_ones_split() {
        let mut damage = Damage::default();
        for i in 0..100 {
            damage.add_inclusive(i, i, i, i);
        }
        assert!(damage.pending.len() <= MAX_PENDING);
        // 2048 × 1024 RGBA = 8 Mio : au moins deux bandes.
        let data = vec![0; 2048 * 1024 * 4];
        let mut damage = Damage::default();
        damage.add_all(2048, 1024);
        let frames = damage.take_frames(&data, 2048 * 4, 2048, 1024);
        assert!(frames.len() >= 2);
        let rows: usize = frames
            .iter()
            .map(|f| match f {
                EngineMessage::Frame { height, rgba, .. } => {
                    assert!(rgba.len() <= MAX_FRAME_BYTES);
                    usize::from(*height)
                }
                _ => 0,
            })
            .sum();
        assert_eq!(rows, 1024);
    }
}
