//! Gráfico de área en braille: cada celda tiene 2 columnas x 4 filas de
//! puntos, así que `h` filas dan `4h` niveles y `w` celdas, `2w` muestras.
//! En ASCII se usa una escala de 5 caracteres por celda.

/// Reduce `values` a `n` puntos tomando el máximo de cada tramo (un pico
/// corto no desaparece al comprimir 15 minutos en 80 columnas). Con menos
/// muestras que puntos se alinean a la derecha (lo más nuevo, al borde).
pub fn resample_max(values: impl ExactSizeIterator<Item = f32>, n: usize) -> Vec<Option<f32>> {
    let len = values.len();
    if n == 0 {
        return Vec::new();
    }
    if len <= n {
        let mut out = vec![None; n - len];
        out.extend(values.map(Some));
        return out;
    }
    let mut out = vec![None; n];
    for (i, v) in values.enumerate() {
        let bucket = i * n / len;
        let slot = &mut out[bucket];
        *slot = Some(slot.map_or(v, |m: f32| m.max(v)));
    }
    out
}

/// Filas de texto (de arriba a abajo) de un área de `width` x `height`
/// celdas para `points` (2 por celda) con escala `0..max`.
pub fn area_rows(
    points: &[Option<f32>],
    max: f32,
    width: usize,
    height: usize,
    ascii: bool,
) -> Vec<String> {
    let levels = height * 4;
    let max = if max > 0.0 { max } else { 1.0 };
    let level = |i: usize| -> usize {
        match points.get(i).copied().flatten() {
            Some(v) if v > 0.0 => {
                (((v / max).clamp(0.0, 1.0) * levels as f32).round() as usize).max(1)
            }
            _ => 0,
        }
    };
    const LEFT: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
    const RIGHT: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
    const ASCII: [char; 5] = [' ', '.', ':', '|', '#'];
    (0..height)
        .map(|r| {
            let from_bottom = height - 1 - r;
            (0..width)
                .map(|c| {
                    let fill = |l: usize| l.saturating_sub(from_bottom * 4).min(4);
                    let (l, rr) = (fill(level(2 * c)), fill(level(2 * c + 1)));
                    if ascii {
                        ASCII[l.max(rr)]
                    } else {
                        let bits: u32 =
                            LEFT[..l].iter().sum::<u32>() + RIGHT[..rr].iter().sum::<u32>();
                        if bits == 0 {
                            ' '
                        } else {
                            char::from_u32(0x2800 + bits).unwrap_or(' ')
                        }
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_keeps_peaks_and_right_aligns() {
        let v = [1.0, 9.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(
            resample_max(v.iter().copied(), 3),
            vec![Some(9.0), Some(3.0), Some(5.0)]
        );
        assert_eq!(
            resample_max([7.0].iter().copied(), 3),
            vec![None, None, Some(7.0)]
        );
        assert!(resample_max(v.iter().copied(), 0).is_empty());
    }

    #[test]
    fn full_and_empty_cells() {
        let pts = vec![Some(100.0), Some(100.0), None, Some(0.0)];
        let rows = area_rows(&pts, 100.0, 2, 2, false);
        assert_eq!(rows, vec!["⣿ ", "⣿ "]);
        // Medio: solo la fila de abajo llena
        let rows = area_rows(&[Some(50.0), Some(50.0)], 100.0, 1, 2, false);
        assert_eq!(rows, vec![" ", "⣿"]);
        // Un valor chico se ve (al menos un punto)
        let rows = area_rows(&[Some(1.0), None], 100.0, 1, 2, false);
        assert_eq!(rows[1], "⡀");
        let rows = area_rows(&pts, 100.0, 2, 1, true);
        assert_eq!(rows, vec!["# "]);
    }

    #[test]
    fn dot_mapping_bottom_up_per_column() {
        // Una fila = 4 niveles: la columna izquierda sube ⡀⡄⡆⡇ y la derecha ⢀⢠⢰⢸
        let left: Vec<String> = (1..=4)
            .map(|l| area_rows(&[Some(l as f32), None], 4.0, 1, 1, false).remove(0))
            .collect();
        assert_eq!(left, ["⡀", "⡄", "⡆", "⡇"]);
        let right: Vec<String> = (1..=4)
            .map(|l| area_rows(&[None, Some(l as f32)], 4.0, 1, 1, false).remove(0))
            .collect();
        assert_eq!(right, ["⢀", "⢠", "⢰", "⢸"]);
        // Las dos columnas se combinan en la misma celda
        assert_eq!(area_rows(&[Some(4.0), Some(1.0)], 4.0, 1, 1, false), ["⣇"]);
    }

    #[test]
    fn scaling_clamps_and_spans_rows() {
        // 3 filas = 12 niveles: 6/12 llena la de abajo y media la del medio
        let rows = area_rows(&[Some(6.0), Some(6.0)], 12.0, 1, 3, false);
        assert_eq!(rows, [" ", "⣤", "⣿"]);
        // Por encima del máximo se recorta (no desborda ni entra en pánico)
        let rows = area_rows(&[Some(500.0), Some(500.0)], 100.0, 1, 2, false);
        assert_eq!(rows, ["⣿", "⣿"]);
        // Máximo 0 (todo en cero) no divide por cero: escala 0..1
        let rows = area_rows(&[Some(0.0), Some(1.0)], 0.0, 1, 1, false);
        assert_eq!(rows, ["⢸"]);
        // Negativos y NaN no dibujan
        let rows = area_rows(&[Some(-3.0), Some(f32::NAN)], 10.0, 1, 1, false);
        assert_eq!(rows, [" "]);
    }

    #[test]
    fn empty_input_and_ascii_scale() {
        // Sin puntos: área en blanco del tamaño pedido
        assert_eq!(area_rows(&[], 100.0, 3, 2, false), ["   ", "   "]);
        assert!(area_rows(&[], 100.0, 3, 0, false).is_empty());
        assert!(resample_max(std::iter::empty(), 4)
            .iter()
            .all(Option::is_none));
        // ASCII: un carácter por nivel, el mayor de las dos columnas
        let rows: Vec<String> = (1..=4)
            .map(|l| area_rows(&[Some(l as f32), Some(0.0)], 4.0, 1, 1, true).remove(0))
            .collect();
        assert_eq!(rows, [".", ":", "|", "#"]);
    }

    #[test]
    fn resample_of_full_history_fits_width() {
        // 900 muestras (15 min) en 80 celdas = 160 puntos, el pico sobrevive
        let mut v = vec![10.0; 900];
        v[450] = 95.0;
        let pts = resample_max(v.into_iter(), 160);
        assert_eq!(pts.len(), 160);
        assert!(pts.iter().all(Option::is_some));
        assert_eq!(pts.iter().flatten().filter(|&&p| p == 95.0).count(), 1);
    }
}
