pub const MAX_PANES: usize = 4;

pub const fn capacity(mixed_splits: bool) -> usize {
    if mixed_splits { MAX_PANES } else { 3 }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneList<T: Copy + Default> {
    items: [T; MAX_PANES],
    len: u8,
}

impl<T: Copy + Default> PaneList<T> {
    pub fn one(item: T) -> Self {
        Self::of(&[item])
    }

    pub fn of(items: &[T]) -> Self {
        let len = items.len().min(MAX_PANES);
        let mut list = Self::default();
        list.items[..len].copy_from_slice(&items[..len]);
        list.len = len as u8;
        list
    }

    pub fn filled(item: T, count: usize) -> Self {
        let len = count.min(MAX_PANES);
        let mut list = Self::default();
        list.items[..len].fill(item);
        list.len = len as u8;
        list
    }
}

impl<T: Copy + Default> Default for PaneList<T> {
    fn default() -> Self {
        Self {
            items: [T::default(); MAX_PANES],
            len: 0,
        }
    }
}

impl<T: Copy + Default> std::ops::Deref for PaneList<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.items[..usize::from(self.len)]
    }
}

impl<T: Copy + Default> std::ops::DerefMut for PaneList<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.items[..usize::from(self.len)]
    }
}

impl<T: Copy + Default> IntoIterator for PaneList<T> {
    type Item = T;
    type IntoIter = std::iter::Take<std::array::IntoIter<T, MAX_PANES>>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter().take(usize::from(self.len))
    }
}

impl<'a, T: Copy + Default> IntoIterator for &'a PaneList<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub fn expanded_shares(
    count: usize,
    focused: usize,
    length: f32,
    gap: f32,
    other: f32,
) -> PaneList<f64> {
    let span = f64::from(length + gap);
    let other = f64::from(other + gap).min(span / count as f64) / span;
    let mut shares = PaneList::filled(other, count);
    shares[focused] = 1. - other * (count - 1) as f64;
    shares
}

pub fn edge_shares(edges: &[f32]) -> Vec<f64> {
    let span = f64::from(edges[edges.len() - 1] - edges[0]);
    edges
        .windows(2)
        .map(|pair| f64::from(pair[1] - pair[0]) / span)
        .collect()
}

pub fn pane_edges(start: f32, length: f32, count: usize, shares: &[f64], gap: f32) -> Vec<f32> {
    let span = length + gap;
    let even = shares.len() != count;
    let mut before = 0.;
    (0..=count)
        .map(|index| {
            let edge = match even {
                true => (span * index as f32 / count as f32).floor(),
                false => (f64::from(span) * before).round() as f32,
            };
            before += shares.get(index).copied().unwrap_or(0.);
            start + edge
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{PaneList, edge_shares, expanded_shares, pane_edges};

    const GAP: f32 = 8.;

    #[test]
    fn a_pane_list_holds_at_most_a_full_split() {
        let four = PaneList::of(&[4, 5, 6, 7, 8]);
        assert_eq!(*four, [4, 5, 6, 7]);
        assert_eq!(four.into_iter().collect::<Vec<_>>(), [4, 5, 6, 7]);
        assert_eq!(*PaneList::one(9), [9]);
        assert!(PaneList::<u64>::default().is_empty());
    }

    #[test]
    fn shares_from_a_dragged_gap_lay_the_pages_out_there() {
        for length in [700., 911., 1174., 1503.] {
            for count in [2, 3, 4] {
                for moved in [-157., -1., 1., 16., 233.] {
                    let mut edges = pane_edges(238., length, count, &[], GAP);
                    edges[1] += moved;
                    let shares = edge_shares(&edges);
                    assert_eq!(pane_edges(238., length, count, &shares, GAP), edges);
                }
            }
        }
    }

    #[test]
    fn even_edges_share_the_span_and_end_a_gap_past_it() {
        let edges = pane_edges(10., 892., 3, &[], GAP);
        assert_eq!(edges, [10., 310., 610., 910.]);
    }

    #[test]
    fn an_expanded_pane_takes_what_the_others_leave() {
        let shares = expanded_shares(3, 1, 1192., GAP, 220.);
        assert_eq!(shares.len(), 3);
        assert_eq!(shares[0], shares[2]);
        assert!(shares[1] > shares[0]);
        assert!((shares.iter().sum::<f64>() - 1.).abs() < 1e-9);

        let narrow = expanded_shares(3, 0, 300., GAP, 220.);
        assert!((narrow[0] - 1. / 3.).abs() < 1e-9);
    }
}
