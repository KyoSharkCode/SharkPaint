//! Layer groups: folders of layers that can hold other groups.
//!
//! The layers stay in one flat stack; each names the group it is directly in,
//! and each group names the group it is in, if any. What holds it together is
//! one rule: the layers inside a group, at any depth, are next to each other
//! in the stack. Every operation here keeps it.

use crate::trfmt;
use super::document::Document;
use std::sync::Arc;

use super::layer::{BlendMode, Layer, LayerGroup, Tile, ONE, TILE};

/// A group whose layers are combined apart and blended in as one.
#[derive(Clone, Copy)]
pub(super) struct Isolated {
    pub id: u64,
    /// 0..=32768, with the opacity of the plain groups around it counted in.
    pub opacity: u32,
    pub blend: BlendMode,
}

/// The id of the group `group` is in; zero for none.
fn parent_of(groups: &[LayerGroup], group: u64) -> u64 {
    groups.iter().find(|g| g.id == group).map_or(0, |g| g.parent)
}

/// The groups `group` is in, itself first and the outermost last. Stops at a
/// group that is not there or at a loop, which never happen in a sound document.
fn chain_of(groups: &[LayerGroup], group: u64) -> Vec<u64> {
    let mut chain = Vec::new();
    let mut at = group;
    while at != 0 && !chain.contains(&at) && groups.iter().any(|g| g.id == at) {
        chain.push(at);
        at = parent_of(groups, at);
    }
    chain
}

/// Whether the layers inside every group are next to each other, and every
/// group's chain of parents ends without going round in a loop.
pub(super) fn nesting_holds(layers: &[Layer], groups: &[LayerGroup]) -> bool {
    for group in groups {
        // Climbing from a sound group reaches the top in fewer steps than there are groups.
        let mut at = group.parent;
        for _ in 0..groups.len() {
            if at == 0 {
                break;
            }
            if !groups.iter().any(|g| g.id == at) {
                return false;
            }
            at = parent_of(groups, at);
        }
        if at != 0 {
            return false;
        }
    }
    let chains: Vec<Vec<u64>> = layers.iter().map(|layer| chain_of(groups, layer.group)).collect();
    if layers.iter().zip(&chains).any(|(layer, chain)| layer.group != 0 && chain.is_empty()) {
        return false; // a layer names a group that is not there
    }
    groups.iter().all(|group| {
        let inside = |chain: &Vec<u64>| chain.contains(&group.id);
        match (chains.iter().position(inside), chains.iter().rposition(inside)) {
            (Some(first), Some(last)) => chains[first..=last].iter().all(inside),
            _ => true,
        }
    })
}

impl Document {
    pub fn groups(&self) -> &[LayerGroup] {
        &self.groups
    }

    pub fn group(&self, id: u64) -> Option<&LayerGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// The groups a group is in, itself first and the outermost last. Pass a
    /// layer's `group` to get everything the layer is inside.
    pub fn group_chain(&self, group: u64) -> Vec<u64> {
        chain_of(&self.groups, group)
    }

    /// How many groups deep a group is: one for a group at the top level.
    pub fn group_depth(&self, group: u64) -> usize {
        self.group_chain(group).len()
    }

    /// Whether `group` is `ancestor` or lies somewhere inside it.
    pub fn group_within(&self, group: u64, ancestor: u64) -> bool {
        self.group_chain(group).contains(&ancestor)
    }

    /// The first and last places in the stack of the layers inside a group,
    /// at any depth.
    pub fn group_range(&self, id: u64) -> Option<(usize, usize)> {
        let inside = |layer: &Layer| self.group_within(layer.group, id);
        Some((self.layers.iter().position(inside)?, self.layers.iter().rposition(inside)?))
    }

    /// Whether a layer is on show, and its opacity (0..=32768), once the
    /// groups it is in are counted in. Groups that blend as one keep their
    /// opacity for the combined result; see [`Document::isolation`].
    pub fn layer_display(&self, layer: &Layer) -> (bool, u32) {
        let mut shown = layer.props.visible;
        let mut opacity = layer.props.opacity.clamp(0.0, 1.0);
        let mut plain = true;
        for id in self.group_chain(layer.group) {
            let Some(group) = self.group(id) else { continue };
            shown &= group.visible && group.opacity > 0.0;
            // Plain groups fade the layer itself, up to the first group that
            // gathers its layers apart; from there on they fade that group.
            plain &= group.blend == BlendMode::Normal;
            if plain {
                opacity *= group.opacity.clamp(0.0, 1.0);
            }
        }
        let opacity = (opacity * ONE as f32).round() as u32;
        (shown && opacity > 0, opacity)
    }

    /// The groups a layer is gathered into before reaching the picture: those
    /// around it that blend as one, the outermost first.
    pub(super) fn isolation(&self, layer: &Layer) -> Vec<Isolated> {
        let mut found: Vec<(u64, BlendMode, f32)> = Vec::new();
        for id in self.group_chain(layer.group) {
            let Some(group) = self.group(id) else { continue };
            let opacity = group.opacity.clamp(0.0, 1.0);
            if group.blend != BlendMode::Normal {
                found.push((group.id, group.blend, opacity));
            } else if let Some(inner) = found.last_mut() {
                // A plain group around one that blends as one fades it.
                inner.2 *= opacity;
            }
        }
        found
            .into_iter()
            .rev()
            .map(|(id, blend, opacity)| Isolated { id, blend, opacity: (opacity * ONE as f32).round() as u32 })
            .collect()
    }

    /// A new, empty group inside `parent`, not yet part of the document.
    fn fresh_group(&mut self, parent: u64) -> LayerGroup {
        LayerGroup {
            id: self.next_version(),
            parent,
            name: trfmt!("Grupo {}", "Group {}", self.groups.len() + 1),
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            collapsed: false,
        }
    }

    fn new_group(&mut self, parent: u64) -> u64 {
        let group = self.fresh_group(parent);
        let id = group.id;
        self.groups.push(group);
        id
    }

    /// What goes along when several layers and groups are picked together:
    /// for each layer of the stack, whether it does, and the groups that go
    /// whole. A group goes whole when it was picked, or when every layer in
    /// it was, so that picking all of a folder's layers never empties it.
    fn picked(&self, layers: &[u64], groups: &[u64]) -> (Vec<bool>, Vec<u64>) {
        let chains: Vec<Vec<u64>> = self.layers.iter().map(|layer| self.group_chain(layer.group)).collect();
        let carried: Vec<bool> = self
            .layers
            .iter()
            .zip(&chains)
            .map(|(layer, chain)| layers.contains(&layer.id) || chain.iter().any(|id| groups.contains(id)))
            .collect();
        let complete = |id: u64| {
            let mut inside = chains.iter().zip(&carried).filter(|(chain, _)| chain.contains(&id)).peekable();
            inside.peek().is_some() && inside.all(|(_, carried)| *carried)
        };
        // Of those, the outermost: what is inside them simply stays inside.
        let whole = self
            .groups
            .iter()
            .filter(|group| complete(group.id) && !self.group_chain(group.parent).into_iter().any(complete))
            .map(|group| group.id)
            .collect();
        (carried, whole)
    }

    /// The stack and the groups with everything picked taken out and put
    /// back, in the order it had, at `at` (a place among the layers left
    /// behind) and inside `into`.
    fn gathered(
        &self,
        carried: &[bool],
        whole: &[u64],
        at: usize,
        into: u64,
        mut groups: Vec<LayerGroup>,
    ) -> (Vec<Layer>, Vec<LayerGroup>) {
        for group in groups.iter_mut().filter(|group| whole.contains(&group.id)) {
            group.parent = into;
        }
        let (mut moved, mut rest) = (Vec::new(), Vec::new());
        for (layer, carried) in self.layers.iter().zip(carried) {
            let mut layer = layer.clone();
            if !carried {
                rest.push(layer);
                continue;
            }
            // A layer picked on its own leaves its group; one that travels
            // inside a whole group keeps its place in it.
            if !self.group_chain(layer.group).iter().any(|id| whole.contains(id)) {
                layer.group = into;
            }
            moved.push(layer);
        }
        rest.splice(at..at, moved);
        (rest, groups)
    }

    /// What goes along when a pick is taken just as it was made: the groups
    /// picked go whole (the outermost of them), and so do the layers in them;
    /// a layer picked on its own stays a layer, even the only one of its group.
    fn picked_as_is(&self, layers: &[u64], groups: &[u64]) -> (Vec<bool>, Vec<u64>) {
        let outermost = |group: &&LayerGroup| {
            groups.contains(&group.id) && !self.group_chain(group.parent).iter().any(|id| groups.contains(id))
        };
        let whole: Vec<u64> = self.groups.iter().filter(outermost).map(|group| group.id).collect();
        let carried = self
            .layers
            .iter()
            .map(|layer| layers.contains(&layer.id) || self.group_chain(layer.group).iter().any(|id| whole.contains(id)))
            .collect();
        (carried, whole)
    }

    /// Where things picked together are gathered: the groups they all share,
    /// the outermost first, and the place among the layers left behind, just
    /// above the topmost of them and never inside a neighbouring group.
    fn gathering(&self, carried: &[bool], whole: &[u64]) -> Option<(Vec<u64>, usize)> {
        let top = carried.iter().rposition(|carried| *carried)?;
        let outside_in = |group: u64| {
            let mut chain = self.group_chain(group);
            chain.reverse();
            chain
        };
        let loose = self.layers.iter().zip(carried).filter(|(layer, carried)| {
            **carried && !self.group_chain(layer.group).iter().any(|id| whole.contains(id))
        });
        let holders = loose.map(|(layer, _)| layer.group).chain(whole.iter().map(|id| parent_of(&self.groups, *id)));
        let mut shared: Option<Vec<u64>> = None;
        for holder in holders {
            let chain = outside_in(holder);
            shared = Some(match shared {
                Some(shared) => shared.iter().zip(&chain).take_while(|(a, b)| a == b).map(|(a, _)| *a).collect(),
                None => chain,
            });
        }
        let shared = shared?;
        let upto = match outside_in(self.layers[top].group).get(shared.len()) {
            Some(child) => self.group_range(*child).map_or(top, |(_, last)| last),
            None => top,
        };
        let at = (0..=upto).filter(|i| !carried[*i]).count();
        Some((shared, at))
    }

    /// Makes one layer out of several layers and groups, by their ids, and
    /// returns its id. The layer holds what they showed together: opacities,
    /// blend modes, masks and the settings of the groups combined are worked
    /// into its pixels; hidden layers are left out; text becomes picture. It
    /// goes where the topmost of them was, inside the group they shared, and
    /// takes that layer's name (or the group's, when one group is combined).
    /// `None` if there is nothing to combine: a single layer on its own.
    pub fn merge_together(&mut self, layers: &[u64], groups: &[u64]) -> Option<u64> {
        let (carried, whole) = self.picked_as_is(layers, groups);
        let count = carried.iter().filter(|carried| **carried).count();
        if count == 0 || (count == 1 && whole.is_empty()) {
            return None;
        }
        let (shared, at) = self.gathering(&carried, &whole)?;
        let parent = shared.last().copied().unwrap_or(0);
        let top = carried.iter().rposition(|carried| *carried)?;
        let in_group = |layer: &Layer| self.group_chain(layer.group).iter().any(|id| whole.contains(id));
        let only_a_group = whole.len() == 1 && self.layers.iter().zip(&carried).all(|(layer, carried)| !carried || in_group(layer));
        let name = match self.group(whole.first().copied().unwrap_or(0)) {
            Some(group) if only_a_group => group.name.clone(),
            _ => self.layers[top].props.name.clone(),
        };

        // A picture of what is picked and nothing else, as it shows inside
        // the group it stays in: that group and those around it play no part.
        let mut apart = Document::new(self.width, self.height);
        apart.groups = self.groups.clone();
        for group in apart.groups.iter_mut().filter(|group| shared.contains(&group.id)) {
            (group.visible, group.opacity, group.blend) = (true, 1.0, BlendMode::Normal);
        }
        // Layers clipped to a layer that is not coming along cannot be
        // clipped to it in the picture. If that is all of them, and to the
        // same layer, the result stays clipped to it instead.
        apart.layers.clear();
        let mut base = (0, false);
        let mut orphans = Vec::new();
        for (index, layer) in self.layers.iter().enumerate() {
            if !layer.props.clip || index == 0 {
                base = (index, carried[index]);
            }
            if !carried[index] {
                continue;
            }
            let mut layer = layer.clone();
            if layer.props.clip && index > 0 && !base.1 {
                layer.props.clip = false;
                orphans.push(base.0);
            }
            apart.layers.push(layer);
        }
        let clipped = orphans.len() == count && orphans.iter().all(|base| *base == orphans[0]);

        let mut merged = Layer::new(self.width, self.height, name);
        apart.composite(apart.bounds(), |_| true, [0; 4], |x, y, color| {
            let Some(color) = color.filter(|color| color[3] > 0) else { return };
            let (x, y) = (x as usize, y as usize);
            let place = merged.tile_index(x / TILE, y / TILE);
            let tile = Arc::make_mut(merged.tiles[place].get_or_insert_with(|| Arc::new(Tile::empty())));
            tile.0[(y % TILE) * TILE + x % TILE] = color.map(|value| value.min(ONE) as u16);
        });
        merged.id = self.next_version();
        merged.version = merged.id;
        merged.group = parent;
        merged.props.clip = clipped;
        let id = merged.id;

        let mut stack: Vec<Layer> =
            self.layers.iter().zip(&carried).filter(|(_, carried)| !**carried).map(|(layer, _)| layer.clone()).collect();
        stack.insert(at, merged);
        if !self.restack(stack, self.groups.clone()) {
            return None;
        }
        self.active_layer = self.layers.iter().position(|layer| layer.id == id).unwrap_or(0);
        Some(id)
    }

    /// Puts several layers and groups, by their ids, together in a new group
    /// and returns its id. They keep the order they had; the new group goes
    /// where the topmost of them was, inside the innermost group that held
    /// them all. Layers left unpicked in between stay outside, underneath.
    pub fn group_together(&mut self, layers: &[u64], groups: &[u64]) -> Option<u64> {
        let (carried, whole) = self.picked(layers, groups);
        let (shared, at) = self.gathering(&carried, &whole)?;
        let parent = shared.last().copied().unwrap_or(0);
        let group = self.fresh_group(parent);
        let id = group.id;
        let mut all = self.groups.clone();
        all.push(group);
        let (stack, all) = self.gathered(&carried, &whole, at, id, all);
        self.restack(stack, all).then_some(id)
    }

    /// Moves several layers and groups, by their ids, to a gap in the stack
    /// and into a group (zero for none), keeping their order; see
    /// [`Document::place_layer`]. Nothing happens, and `false` comes back, if
    /// nothing would move or a group would end up in two pieces or inside itself.
    pub fn place_together(&mut self, layers: &[u64], groups: &[u64], gap: usize, parent: u64) -> bool {
        if gap > self.layers.len() || (parent != 0 && self.group(parent).is_none()) {
            return false;
        }
        let (carried, whole) = self.picked(layers, groups);
        if !carried.contains(&true) || whole.iter().any(|id| self.group_within(parent, *id)) {
            return false;
        }
        let at = (0..gap).filter(|i| !carried[*i]).count();
        let (stack, all) = self.gathered(&carried, &whole, at, parent, self.groups.clone());
        let same = all == self.groups && stack.iter().zip(&self.layers).all(|(a, b)| a.id == b.id && a.group == b.group);
        !same && self.restack(stack, all)
    }

    /// Copies several layers and groups, by their ids, as one undoable step.
    /// A group is copied whole, with the groups and layers in it, and its copy
    /// goes just above it, in the same place; a layer's copy goes just above
    /// the layer, in the same group. The copies of what was picked are named
    /// "… copia". Returns each thing copied with its copy, as (original, copy)
    /// ids: the layers picked on their own, then the groups.
    #[allow(clippy::type_complexity)]
    pub fn duplicate_together(&mut self, layers: &[u64], groups: &[u64]) -> Option<(Vec<(u64, u64)>, Vec<(u64, u64)>)> {
        // The groups that go whole: those picked, unless a group around them was too.
        let before = self.groups.clone();
        let whole: Vec<u64> = before
            .iter()
            .filter(|group| groups.contains(&group.id) && !chain_of(&before, group.parent).iter().any(|id| groups.contains(id)))
            .map(|group| group.id)
            .collect();
        // For each layer, the whole group it travels in, if any.
        let carrier = |layer: &Layer| chain_of(&before, layer.group).into_iter().find(|id| whole.contains(id));
        if !self.layers.iter().any(|layer| layers.contains(&layer.id) || carrier(layer).is_some()) {
            return None;
        }
        self.checkpoint_layers();
        let in_hand = self.layers[self.active_layer].id;

        // Every group inside a whole one gets a twin; the twins nest as the originals do.
        let mut twins: Vec<(u64, u64)> = Vec::new();
        for group in &before {
            if chain_of(&before, group.id).iter().any(|id| whole.contains(id)) {
                twins.push((group.id, self.next_version()));
            }
        }
        let twin = |id: u64| twins.iter().find(|(from, _)| *from == id).map(|(_, to)| *to);
        for group in &before {
            let Some(id) = twin(group.id) else { continue };
            let mut copy = group.clone();
            copy.id = id;
            if whole.contains(&group.id) {
                copy.name = trfmt!("{} copia", "{} copy", copy.name);
            } else {
                copy.parent = twin(group.parent).unwrap_or(group.parent);
            }
            self.groups.push(copy);
        }

        // The stack again, each copy right above what it copies: a layer's at
        // once, a group's when the last of its layers has gone by.
        let stack = std::mem::take(&mut self.layers);
        let mut copied: Vec<(u64, u64)> = Vec::new();
        let mut waiting: Vec<Layer> = Vec::new();
        let mut walking: Option<u64> = None;
        let mut hand = in_hand;
        for layer in stack {
            let within = carrier(&layer);
            if within != walking {
                self.layers.append(&mut waiting);
            }
            walking = within;
            let picked = layers.contains(&layer.id);
            let mut copy = (within.is_some() || picked).then(|| layer.clone());
            self.layers.push(layer);
            let Some(mut copy) = copy.take() else { continue };
            let original = copy.id;
            copy.id = self.next_version();
            if original == in_hand {
                hand = copy.id;
            }
            if within.is_some() {
                copy.group = twin(copy.group).unwrap_or(copy.group);
                waiting.push(copy);
            } else {
                copy.props.name = trfmt!("{} copia", "{} copy", copy.props.name);
                copied.push((original, copy.id));
                self.layers.push(copy);
            }
        }
        self.layers.append(&mut waiting);
        // The copy of the layer in hand is the one in hand now.
        self.active_layer = self.layers.iter().position(|layer| layer.id == hand).unwrap_or(0);
        self.mark_dirty(self.bounds());
        let groups = whole.iter().filter_map(|id| Some((*id, twin(*id)?))).collect();
        Some((copied, groups))
    }

    /// Deletes several layers and groups, by their ids, with everything the
    /// groups hold, as one undoable step. At least one layer must be left.
    pub fn delete_together(&mut self, layers: &[u64], groups: &[u64]) -> bool {
        let (carried, _) = self.picked(layers, groups);
        if !carried.contains(&true) || !carried.contains(&false) {
            return false;
        }
        self.checkpoint_layers();
        // The layer just under the active one takes over if that one goes.
        let below = (0..self.active_layer).filter(|i| !carried[*i]).count();
        self.active_layer = if carried[self.active_layer] { below.saturating_sub(1) } else { below };
        let mut carried = carried.into_iter();
        self.layers.retain(|_| !carried.next().unwrap_or(false));
        self.prune_groups();
        self.mark_dirty(self.bounds());
        true
    }

    /// Puts the active layer in a new group of its own, inside the group it
    /// was in, and returns the new group's id.
    pub fn group_active_layer(&mut self) -> Option<u64> {
        self.checkpoint_layers();
        let index = self.active_layer;
        let id = self.new_group(self.layers[index].group);
        self.layers[index].group = id;
        self.mark_dirty(self.bounds());
        Some(id)
    }

    /// Wraps a group in a new group, which takes its place inside whatever
    /// the group was in. Returns the new group's id.
    pub fn group_group(&mut self, id: u64) -> Option<u64> {
        let parent = self.group(id)?.parent;
        self.checkpoint_layers();
        let outer = self.new_group(parent);
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
            group.parent = outer;
        }
        self.mark_dirty(self.bounds());
        Some(outer)
    }

    /// Dissolves a group; its layers and the groups in it stay where they
    /// are, one level up.
    pub fn ungroup(&mut self, id: u64) -> bool {
        let Some(parent) = self.group(id).map(|g| g.parent) else { return false };
        self.checkpoint_layers();
        for layer in self.layers.iter_mut().filter(|l| l.group == id) {
            layer.group = parent;
        }
        for group in self.groups.iter_mut().filter(|g| g.parent == id) {
            group.parent = parent;
        }
        self.groups.retain(|g| g.id != id);
        self.prune_groups();
        self.mark_dirty(self.bounds());
        true
    }

    /// Moves the active layer one step up (`true`) or down the stack. Next to
    /// a group it steps into it; at the edge of its own group it steps out,
    /// one level at a time.
    pub fn move_layer(&mut self, up: bool) -> bool {
        let from = self.active_layer;
        let to = if up { from + 1 } else { from.wrapping_sub(1) };
        let own = self.layers[from].group;
        if to >= self.layers.len() {
            // Nothing beyond, but the layer can still step out of its group.
            if own == 0 {
                return false;
            }
            self.checkpoint_layers();
            self.layers[from].group = parent_of(&self.groups, own);
            self.prune_groups();
            self.mark_dirty(self.bounds());
            return true;
        }
        self.checkpoint_layers();
        let next = self.layers[to].group;
        let towards = self.group_chain(next);
        if own == next {
            self.layers.swap(from, to);
            self.active_layer = to;
        } else if own == 0 || towards.contains(&own) {
            // The neighbour is in a group inside this layer's own: step into
            // the one that starts right here.
            let own_at = towards.iter().position(|g| *g == own).unwrap_or(towards.len());
            self.layers[from].group = towards[own_at - 1];
        } else {
            self.layers[from].group = parent_of(&self.groups, own);
            self.prune_groups();
        }
        self.mark_dirty(self.bounds());
        true
    }

    /// Moves a whole group one step up (`true`) or down the stack: past the
    /// layer or the group next to it, or, at the edge of the group it is in,
    /// out of that group.
    pub fn move_group(&mut self, id: u64, up: bool) -> bool {
        let Some((first, last)) = self.group_range(id) else { return false };
        let parent = parent_of(&self.groups, id);
        let beyond = if up { last + 1 } else { first.wrapping_sub(1) };
        let Some(neighbour) = self.layers.get(beyond).map(|layer| layer.group) else {
            // The end of the stack: all that is left is to step out.
            if parent == 0 {
                return false;
            }
            self.checkpoint_layers();
            let outer = parent_of(&self.groups, parent);
            if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                group.parent = outer;
            }
            self.mark_dirty(self.bounds());
            return true;
        };
        let around = self.group_chain(neighbour);
        self.checkpoint_layers();
        if parent != 0 && !around.contains(&parent) {
            // The neighbour is outside the group this one is in: step out.
            let outer = parent_of(&self.groups, parent);
            if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
                group.parent = outer;
            }
            self.mark_dirty(self.bounds());
            return true;
        }
        // The neighbour is a layer beside this group, or lies in a group
        // beside it: go past the whole of that.
        let parent_at = around.iter().position(|g| *g == parent).unwrap_or(around.len());
        let (from, to) = match parent_at.checked_sub(1).and_then(|at| self.group_range(around[at])) {
            Some((_, other_last)) if up => (first, other_last.max(beyond)),
            Some((other_first, _)) => (other_first.min(beyond), last),
            None if up => (first, beyond),
            None => (beyond, last),
        };
        let active = self.layers[self.active_layer].id;
        let members = last - first + 1;
        if up {
            self.layers[from..=to].rotate_left(members);
        } else {
            self.layers[from..=to].rotate_right(members);
        }
        self.active_layer = self.layers.iter().position(|l| l.id == active).unwrap_or(0);
        self.mark_dirty(self.bounds());
        true
    }

    /// Moves a layer to a gap in the stack and into a group (zero for none), as
    /// when it is dragged in the layer list. Gap `g` is the place just under
    /// the layer now at index `g`; gap `len` is the top. Nothing happens, and
    /// `false` comes back, if the layer would not move or the move would
    /// leave a group in two pieces.
    pub fn place_layer(&mut self, from: usize, gap: usize, group: u64) -> bool {
        if from >= self.layers.len() || gap > self.layers.len() || (group != 0 && self.group(group).is_none()) {
            return false;
        }
        let to = if gap > from { gap - 1 } else { gap };
        if to == from && self.layers[from].group == group {
            return false;
        }
        let mut layers = self.layers.clone();
        let mut layer = layers.remove(from);
        layer.group = group;
        layers.insert(to, layer);
        self.restack(layers, self.groups.clone())
    }

    /// Moves a whole group, with everything in it, to a gap in the stack and
    /// into another group (zero for none); see [`Document::place_layer`]. A
    /// group cannot go inside itself.
    pub fn place_group(&mut self, id: u64, gap: usize, parent: u64) -> bool {
        let Some((first, last)) = self.group_range(id) else { return false };
        if gap > self.layers.len() || (parent != 0 && self.group(parent).is_none()) || self.group_within(parent, id) {
            return false;
        }
        let stays = (first..=last + 1).contains(&gap);
        if stays && parent_of(&self.groups, id) == parent {
            return false; // it is already there
        }
        let mut layers = self.layers.clone();
        if !stays {
            let block: Vec<Layer> = layers.drain(first..=last).collect();
            let at = if gap > last { gap - block.len() } else { gap };
            layers.splice(at..at, block);
        }
        let mut groups = self.groups.clone();
        if let Some(group) = groups.iter_mut().find(|g| g.id == id) {
            group.parent = parent;
        }
        self.restack(layers, groups)
    }

    /// Takes a new order for the layers and a new arrangement of the groups
    /// as one undoable step, unless it would leave some group's layers apart
    /// from each other.
    fn restack(&mut self, layers: Vec<Layer>, groups: Vec<LayerGroup>) -> bool {
        if !nesting_holds(&layers, &groups) {
            return false;
        }
        self.checkpoint_layers();
        let active = self.layers[self.active_layer].id;
        self.layers = layers;
        self.groups = groups;
        self.active_layer = self.layers.iter().position(|l| l.id == active).unwrap_or(0);
        self.prune_groups();
        self.mark_dirty(self.bounds());
        true
    }

    /// Folds or unfolds a group in the layer list. Not an undo step.
    pub fn set_group_collapsed(&mut self, id: u64, collapsed: bool) {
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == id) {
            group.collapsed = collapsed;
        }
    }

    /// Drops groups that hold no layer any more, at any depth.
    pub(super) fn prune_groups(&mut self) {
        let mut used: Vec<u64> = Vec::new();
        for layer in &self.layers {
            for id in chain_of(&self.groups, layer.group) {
                if !used.contains(&id) {
                    used.push(id);
                }
            }
        }
        self.groups.retain(|g| used.contains(&g.id));
    }

    /// Makes loaded groups sound: fresh ids that cannot clash with anything
    /// made later, parents that exist, and layers next to each other. Groups
    /// that cannot be made sense of are dropped, leaving their layers loose.
    pub(super) fn adopt_groups(&mut self, groups: Vec<LayerGroup>) {
        let renamed: Vec<(u64, u64)> = groups.iter().map(|group| (group.id, self.next_version())).collect();
        let rename = |old: u64| renamed.iter().find(|(from, _)| *from == old).map_or(0, |(_, to)| *to);
        for layer in &mut self.layers {
            layer.group = rename(layer.group);
        }
        self.groups = groups
            .into_iter()
            .map(|mut group| {
                group.id = rename(group.id);
                group.parent = rename(group.parent);
                group
            })
            .collect();
        if !nesting_holds(&self.layers, &self.groups) {
            // Try again without the nesting, then without the groups at all.
            for group in &mut self.groups {
                group.parent = 0;
            }
            if !nesting_holds(&self.layers, &self.groups) {
                self.groups.clear();
                for layer in &mut self.layers {
                    layer.group = 0;
                }
            }
        }
        self.prune_groups();
    }
}
