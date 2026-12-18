//! Reversing items (D-13): a flag on the item, so nothing is written and reversing again
//! gives back what was there. The item keeps its stretch of the source and its place;
//! the engine plays the stretch from its end, and the window draws it so.

use crate::Error;
use crate::actions::{ActionDef, TIMELINE, edit};
use crate::session::Session;
use moody_model::{Item, Op};

pub(crate) fn actions() -> Vec<ActionDef> {
    vec![edit("item.toggle_reverse", "Reverse items", TIMELINE, &[], has_selection, |t, _| {
        let items: Vec<Item> = t.selected_items().into_iter().map(|p| p.item).filter(|i| i.source().is_some()).collect();
        if items.is_empty() {
            return Err(Error::Refused("only audio items can be reversed".into()));
        }
        let on = !items.iter().all(|i| i.reversed);
        for item in items.into_iter().filter(|i| i.reversed != on) {
            t.apply(Op::SetItem(Item { reversed: on, ..item }))?;
        }
        Ok(())
    })]
}

fn has_selection(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}
