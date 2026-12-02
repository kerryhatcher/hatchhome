use crate::{
    controller::{Target, TargetId, sidebar_entries},
    ui::{ControllerWindow, SidebarItem, SidebarRow, TargetRow},
};
use slint::{Model, VecModel};
use std::{collections::BTreeSet, rc::Rc};

#[derive(Default)]
pub struct Sidebar {
    targets: Vec<Target>,
    expanded_groups: BTreeSet<String>,
    rows: Rc<VecModel<SidebarRow>>,
}

impl Sidebar {
    pub fn bind(&self, window: &ControllerWindow) {
        window.set_sidebar_rows(Rc::clone(&self.rows).into());
    }

    pub fn target(&self, index: usize) -> Option<&Target> {
        self.targets.get(index)
    }

    pub fn set_targets(&mut self, window: &ControllerWindow, targets: Vec<Target>) {
        let selected = usize::try_from(window.get_selected_index())
            .ok()
            .and_then(|index| self.target(index));
        let retained = selected
            .and_then(|selected| targets.iter().position(|target| target.id == selected.id))
            .and_then(|index| i32::try_from(index).ok());

        let rows: Vec<_> = sidebar_entries(&targets)
            .into_iter()
            .map(|entry| {
                let group = matches!(targets[entry.target].id, TargetId::Group(_));
                SidebarRow {
                    item: sidebar_item(&targets, entry.target),
                    group,
                    expanded: group && self.expanded_groups.contains(&targets[entry.target].name),
                    children: Rc::new(VecModel::from_iter(
                        entry
                            .children
                            .into_iter()
                            .map(|index| sidebar_item(&targets, index)),
                    ))
                    .into(),
                }
            })
            .collect();
        self.rows.set_vec(rows);

        let details = targets.iter().map(|target| {
            let capabilities = target.capabilities.unwrap_or_default();
            TargetRow {
                name: target.name.as_str().into(),
                details: target.details.as_str().into(),
                capabilities_known: target.capabilities.is_some(),
                power: capabilities.power,
                brightness: capabilities.brightness,
                color: capabilities.color,
            }
        });
        window.set_targets(Rc::new(VecModel::from_iter(details)).into());
        window.set_selected_index(
            retained
                .filter(|index| self.is_visible(*index))
                .or_else(|| self.rows.row_data(0).map(|row| row.item.target_index))
                .unwrap_or(-1),
        );
        self.targets = targets;
    }

    pub fn toggle_group(&mut self, window: &ControllerWindow, index: usize) {
        let Some(mut row) = self.rows.row_data(index).filter(|row| row.group) else {
            return;
        };
        let group = row.item.label.to_string();
        let group_index = row.item.target_index;
        row.expanded = !row.expanded;
        if row.expanded {
            self.expanded_groups.insert(group);
        } else {
            self.expanded_groups.remove(&group);
        }
        self.rows.set_row_data(index, row);
        if !self.is_visible(window.get_selected_index()) {
            window.set_selected_index(group_index);
        }
    }

    fn is_visible(&self, index: i32) -> bool {
        self.rows.iter().any(|row| {
            row.item.target_index == index
                || (row.expanded && row.children.iter().any(|child| child.target_index == index))
        })
    }
}

fn sidebar_item(targets: &[Target], index: usize) -> SidebarItem {
    SidebarItem {
        label: targets[index].name.as_str().into(),
        target_index: i32::try_from(index).unwrap_or(-1),
    }
}
