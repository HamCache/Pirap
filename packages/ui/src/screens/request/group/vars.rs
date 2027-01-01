use gpui_kit::{Context, Window};

use super::GroupTab;
use crate::screens::environment::model::VariableRow;
use crate::screens::request::RequestScreen;
use crate::shared::Outbox;
use crate::shared::variables::{EditsVariables, VariableTable, Variables};

impl EditsVariables for RequestScreen {
    fn variables(&self) -> Variables<'_> {
        self.model.variables()
    }

    fn rows_of_variables(&mut self) -> &mut [VariableRow] {
        let page = self.model.page.as_mut();
        let group = page.and_then(|page| page.group.as_mut());
        group.map_or(&mut [], |group| &mut group.rows)
    }

    fn table(&self) -> &VariableTable {
        &self.variables
    }

    fn table_mut(&mut self) -> &mut VariableTable {
        &mut self.variables
    }

    fn outbox(&self) -> &Outbox {
        &self.outbox
    }
}

impl RequestScreen {
    pub(in crate::screens::request) fn show_the_unfinished_variable(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_group_tab(GroupTab::Vars, window, cx);
        self.open_what_waited();
        self.focus_the_edit(window, cx);
    }
}
