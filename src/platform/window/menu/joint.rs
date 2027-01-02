use super::super::Shape;
use windows::Win32::Foundation::{POINT, RECT};

const TOP_LEFT: usize = 0;
const TOP_RIGHT: usize = 1;
const BOTTOM_RIGHT: usize = 2;
const BOTTOM_LEFT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::platform::window) struct Notch {
    pub(in crate::platform::window) corner: POINT,
    pub(in crate::platform::window) toward: [i32; 2],
    pub(in crate::platform::window) radius: i32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Member {
    pub(super) shape: Shape,
    pub(super) held: [bool; 4],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Group {
    pub(super) members: Vec<usize>,
    pub(super) notches: Vec<Notch>,
}

pub(super) fn arrange(members: &mut [Member]) -> Vec<Group> {
    let covered: Vec<Option<usize>> = (0..members.len()).map(|position| covered(members, position)).collect();
    let mut groups: Vec<Group> = Vec::new();
    for position in 0..members.len() {
        let apart = covered.iter().skip(position).any(|covered| covered.is_some_and(|under| under + 1 == position));
        let joint = position.checked_sub(1).filter(|_| !apart).and_then(|above| joint(members, above, position));
        match (joint, groups.last_mut()) {
            (Some(notches), Some(group)) => {
                group.members.push(position);
                group.notches.extend(notches);
            }
            _ => groups.push(Group { members: vec![position], notches: Vec::new() }),
        }
    }
    groups
}

fn covered(members: &[Member], position: usize) -> Option<usize> {
    let child = members.get(position)?.shape;
    let parent = position.checked_sub(1)?;
    let room = child.radii.into_iter().fold(0, i32::max) * 2;
    members.iter().take(position).enumerate().rev().find_map(|(at, other)| {
        let room = if at == parent { 0 } else { room };
        overlap(other.shape.rect, child.rect, room).then_some(at)
    })
}

fn joint(members: &mut [Member], above: usize, position: usize) -> Option<Vec<Notch>> {
    let (parent, child) = (*members.get(above)?, *members.get(position)?);
    let (joined, child, notches) = join(parent.shape, child.shape)?;
    let held = parent.held.iter().zip(parent.shape.radii.iter().zip(joined.radii));
    if held.into_iter().any(|(held, (before, after))| *held && *before != after) {
        return None;
    }
    members.get_mut(above)?.shape = joined;
    members.get_mut(position)?.shape = child;
    Some(notches)
}

fn overlap(a: RECT, b: RECT, room: i32) -> bool {
    a.left - room < b.right && b.left < a.right + room && a.top - room < b.bottom && b.top < a.bottom + room
}

fn join(parent: Shape, child: Shape) -> Option<(Shape, Shape, Vec<Notch>)> {
    let radius = child.radii.into_iter().fold(0, i32::max);
    if parent.rect.top >= child.rect.bottom || child.rect.top >= parent.rect.bottom {
        return None;
    }
    let (mut left, mut right) = (parent, child);
    let leftward = child.rect.right == parent.rect.left;
    if leftward {
        std::mem::swap(&mut left, &mut right);
    } else if child.rect.left != parent.rect.right {
        return None;
    }
    let (above, below) = (right.rect.top - left.rect.top, left.rect.bottom - right.rect.bottom);
    let notches = [
        meet(&mut left.radii[TOP_RIGHT], &mut right.radii[TOP_LEFT], above, radius).map(|(across, radius)| Notch {
            corner: POINT { x: left.rect.right, y: left.rect.top.max(right.rect.top) },
            toward: [across, -1],
            radius,
        }),
        meet(&mut left.radii[BOTTOM_RIGHT], &mut right.radii[BOTTOM_LEFT], below, radius).map(|(across, radius)| {
            Notch {
                corner: POINT { x: left.rect.right, y: left.rect.bottom.min(right.rect.bottom) },
                toward: [across, 1],
                radius,
            }
        }),
    ];
    let (parent, child) = if leftward { (right, left) } else { (left, right) };
    Some((parent, child, notches.into_iter().flatten().collect()))
}

fn meet(left: &mut i32, right: &mut i32, step: i32, radius: i32) -> Option<(i32, i32)> {
    let height = step.abs();
    let (outer, inner, across) = if step >= 0 { (left, right, 1) } else { (right, left, -1) };
    *inner = 0;
    *outer = (*outer).min(height / 2);
    Some((across, radius.min(height - *outer))).filter(|(_, radius)| *radius > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIUS: i32 = 8;

    fn member(left: i32, top: i32, right: i32, bottom: i32) -> Member {
        Member { shape: Shape { rect: RECT { left, top, right, bottom }, radii: [RADIUS; 4] }, held: [false; 4] }
    }

    fn radii(members: &[Member]) -> Vec<[i32; 4]> {
        members.iter().map(|member| member.shape.radii).collect()
    }

    fn notch(x: i32, y: i32, toward: [i32; 2], radius: i32) -> Notch {
        Notch { corner: POINT { x, y }, toward, radius }
    }

    #[test]
    fn a_submenu_lower_and_longer_than_its_menu_shares_one_outline_with_it() {
        let mut menus = [member(0, 0, 100, 200), member(100, 40, 300, 400)];
        let groups = arrange(&mut menus);
        assert_eq!(radii(&menus), [[8, 8, 0, 8], [0, 8, 8, 8]]);
        let notches = vec![notch(100, 40, [1, -1], 8), notch(100, 200, [-1, 1], 8)];
        assert_eq!(groups, [Group { members: vec![0, 1], notches }]);
    }

    #[test]
    fn a_submenu_level_with_its_menu_continues_its_edges_straight() {
        let mut menus = [member(0, 0, 100, 200), member(100, 0, 300, 200)];
        let groups = arrange(&mut menus);
        assert_eq!(radii(&menus), [[8, 0, 0, 8], [0, 8, 8, 0]]);
        assert_eq!(groups, [Group { members: vec![0, 1], notches: Vec::new() }]);
    }

    #[test]
    fn a_small_step_fits_both_curves_into_its_height() {
        let mut menus = [member(0, 0, 100, 200), member(100, 10, 300, 200)];
        let groups = arrange(&mut menus);
        assert_eq!(radii(&menus), [[8, 5, 0, 8], [0, 8, 8, 0]]);
        assert_eq!(groups[0].notches, [notch(100, 10, [1, -1], 5)]);
    }

    #[test]
    fn a_submenu_on_the_left_mirrors_the_joint() {
        let mut menus = [member(300, 0, 400, 200), member(100, 40, 300, 400)];
        let groups = arrange(&mut menus);
        assert_eq!(radii(&menus), [[8, 8, 8, 0], [8, 0, 8, 8]]);
        assert_eq!(groups[0].notches, [notch(300, 40, [-1, -1], 8), notch(300, 200, [1, 1], 8)]);
    }

    fn grouped(groups: &[Group]) -> Vec<&[usize]> {
        groups.iter().map(|group| group.members.as_slice()).collect()
    }

    #[test]
    fn a_submenu_covering_an_earlier_menu_still_joins_the_one_it_opened_from() {
        let mut menus = [member(200, 0, 400, 400), member(0, 40, 200, 300), member(200, 20, 450, 500)];
        let groups = arrange(&mut menus);
        assert_eq!(grouped(&groups), [&[0][..], &[1, 2]], "the covered menu lies apart below the two");
        assert_eq!(radii(&menus), [[8, 8, 8, 8], [8, 0, 0, 8], [8, 8, 8, 8]]);
        assert_eq!(groups[1].notches, [notch(200, 40, [-1, -1], 8), notch(200, 300, [-1, 1], 8)]);
    }

    #[test]
    fn menus_close_together_on_one_side_are_not_joined_to_each_other() {
        let mut menus = [member(200, 0, 400, 100), member(0, 40, 200, 300), member(200, 110, 450, 300)];
        assert_eq!(grouped(&arrange(&mut menus)), [&[0][..], &[1, 2]]);
        let mut menus = [member(200, 0, 400, 100), member(0, 40, 200, 300), member(50, 80, 300, 300)];
        assert_eq!(grouped(&arrange(&mut menus)), [&[0, 1][..], &[2]], "one over its own parent is a card");
    }

    #[test]
    fn three_menus_going_left_share_one_outline() {
        let mut menus = [member(400, 0, 600, 300), member(200, 40, 400, 400), member(0, 80, 200, 200)];
        assert_eq!(grouped(&arrange(&mut menus)), [&[0, 1, 2][..]]);
        assert_eq!(radii(&menus), [[8, 8, 8, 0], [8, 0, 8, 8], [8, 0, 0, 8]]);
    }

    #[test]
    fn a_joint_never_changes_a_corner_of_the_search_bar() {
        let bar = Member { held: [true, true, false, false], ..member(0, 0, 100, 200) };
        assert_eq!(arrange(&mut [bar, member(100, 0, 300, 400)]).len(), 2);
        assert_eq!(arrange(&mut [bar, member(100, 40, 300, 400)]).len(), 1);
    }
}
