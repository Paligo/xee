use xee_xpath_ast::Pattern;
use xot::Xot;

use crate::context::TypeTableRef;
use crate::function;
use crate::interpreter::Interpreter;
use crate::pattern::pattern_core::PredicateMatcher;
use crate::sequence::Item;

#[derive(Debug, Default)]
pub struct PatternLookup<V: Clone> {
    pub(crate) patterns: Vec<(Pattern<function::InlineFunctionId>, V)>,
}

pub(crate) struct InterpreterPredicateMatcher<'a> {
    interpreter: &'a mut Interpreter<'a>,
}

impl<'a> InterpreterPredicateMatcher<'a> {
    pub(crate) fn new(interpreter: &'a mut Interpreter<'a>) -> Self {
        Self { interpreter }
    }
}

// Position is one-based. Count the remaining nodes to avoid scanning the
// same siblings twice.
fn position_and_size(
    mut siblings: impl Iterator<Item = xot::Node>,
    node: xot::Node,
) -> Option<(usize, usize)> {
    let position = siblings.position(|sibling| sibling == node)? + 1;
    Some((position, position + siblings.count()))
}

impl PredicateMatcher for Interpreter<'_> {
    fn match_predicate(
        &mut self,
        inline_function_id: function::InlineFunctionId,
        item: &Item,
    ) -> bool {
        // TODO: extract 'call_function_id_with_arguments' that is used also by
        // apply_templates_sequence. call it with context, position and length,
        // again see apply_templates_sequence
        let function = function::InlineFunctionData::new(inline_function_id, Vec::new()).into();
        let arguments = if let Item::Node(node) = item {
            if let Some(parent) = self.xot().parent(*node) {
                // Attributes have a parent but are absent from its child axis.
                // TODO: narrow the axis by the node test and earlier predicates.
                let focus = if self.xot().is_attribute_node(*node) {
                    position_and_size(self.xot().attribute_nodes(parent), *node)
                } else {
                    position_and_size(self.xot().children(parent), *node)
                };
                let Some((position, size)) = focus else {
                    return false;
                };
                [
                    item.clone().into(),
                    (position as u64).into(),
                    (size as u64).into(),
                ]
            } else {
                [item.clone().into(), 1.into(), 1.into()]
            }
        } else {
            [item.clone().into(), 1.into(), 1.into()]
        };

        // the specification says to swallow any errors
        // TODO: log errors somehow here?
        let value = self.call_function_with_arguments(&function, &arguments);
        if let Ok(value) = value {
            value.effective_boolean_value().unwrap_or(false)
        } else {
            false
        }
    }

    fn xot(&self) -> &Xot {
        self.xot()
    }

    fn type_table(&self) -> &TypeTableRef {
        &self.state.type_table
    }
}

impl<V: Clone> PatternLookup<V> {
    pub(crate) fn new() -> Self {
        Self {
            patterns: Vec::new(),
        }
    }

    pub(crate) fn add_rules(&mut self, rules: Vec<(Pattern<function::InlineFunctionId>, V)>) {
        self.patterns.extend(rules);
    }

    pub(crate) fn lookup(
        &self,
        mut matches: impl FnMut(&Pattern<function::InlineFunctionId>) -> bool,
    ) -> Option<&V> {
        self.patterns
            .iter()
            .find(|(pattern, _)| matches(pattern))
            .map(|(_, value)| value)
    }

    pub(crate) fn collect_matching(
        &self,
        mut matches: impl FnMut(&Pattern<function::InlineFunctionId>) -> bool,
    ) -> Vec<V>
    where
        V: Clone,
    {
        self.patterns
            .iter()
            .filter_map(|(pattern, value)| {
                if matches(pattern) {
                    Some(value.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    pub(crate) fn lookup_with_filter(
        &self,
        mut matches: impl FnMut(&Pattern<function::InlineFunctionId>) -> bool,
        mut accept: impl FnMut(&V) -> bool,
    ) -> Option<&V> {
        self.patterns
            .iter()
            .find(|(pattern, value)| accept(value) && matches(pattern))
            .map(|(_, value)| value)
    }
}
