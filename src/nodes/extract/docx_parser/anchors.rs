use std::collections::{HashMap, HashSet};

use anyhow::Result;
use quick_xml::events::{BytesStart, Event};

use super::super::resource::Budget;
use super::blocks::FALLBACK;
use super::{WordXml, visit_attributes};

pub(super) struct AnchorCollector<'set, 'id> {
    comment_ids: &'set HashSet<&'id str>,
    open: HashSet<String>,
    anchors: HashMap<String, String>,
    in_text: bool,
    /// Open `mc:Fallback` elements. A fallback repeats its `mc:Choice`, so
    /// its ranges and text are not observed, as in the block builder.
    fallback_depth: u64,
}

impl<'set, 'id> AnchorCollector<'set, 'id> {
    pub(super) fn new(comment_ids: &'set HashSet<&'id str>) -> Self {
        Self {
            comment_ids,
            open: HashSet::new(),
            anchors: HashMap::new(),
            in_text: false,
            fallback_depth: 0,
        }
    }

    pub(super) fn observe(
        &mut self,
        event: &Event<'_>,
        scope: WordXml<'_>,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        budget.charge_item("DOCX document comment-range events")?;
        let is_empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(event) if scope.element(event.name()).as_ref() == FALLBACK => {
                self.fallback_depth = self.fallback_depth.saturating_add(1);
            }
            Event::End(event) if scope.element(event.name()).as_ref() == FALLBACK => {
                self.fallback_depth = self.fallback_depth.saturating_sub(1);
            }
            _ if self.fallback_depth > 0 => {}
            Event::Start(event) | Event::Empty(event) => match scope.element(event.name()).as_ref()
            {
                "w:commentRangeStart" => self.update_ranges(event, true, scope, budget)?,
                "w:commentRangeEnd" => self.update_ranges(event, false, scope, budget)?,
                "w:t" => self.in_text = !is_empty,
                _ => {}
            },
            Event::Text(event) if self.in_text && !self.open.is_empty() => {
                self.append_text(event.as_ref(), budget)?;
            }
            Event::End(event) if scope.element(event.name()).as_ref() == "w:t" => {
                self.in_text = false
            }
            Event::End(event) if scope.element(event.name()).as_ref() == "w:p" => {
                self.append_text("\n", budget)?
            }
            Event::Eof if !self.open.is_empty() => {
                anyhow::bail!(
                    "extract_word: {} unclosed comment range(s) in word/document.xml",
                    self.open.len()
                );
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn finish(self) -> HashMap<String, String> {
        self.anchors
    }

    fn append_text(&mut self, text: &str, budget: &mut Budget<'_>) -> Result<()> {
        let open_count = u64::try_from(self.open.len()).unwrap_or(u64::MAX);
        budget.charge_items(open_count, "DOCX comment anchor fan-out")?;
        let matched = self
            .open
            .iter()
            .filter(|id| self.comment_ids.contains(id.as_str()))
            .count() as u64;
        budget.charge_output(
            (text.len() as u64).saturating_mul(matched),
            "DOCX anchored comment text",
        )?;
        for id in self
            .open
            .iter()
            .filter(|id| self.comment_ids.contains(id.as_str()))
        {
            let anchor = self.anchors.entry(id.clone()).or_default();
            anchor.push_str(text);
        }
        Ok(())
    }

    fn update_ranges(
        &mut self,
        event: &BytesStart<'_>,
        insert: bool,
        scope: WordXml<'_>,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        visit_attributes(
            event,
            "word/document.xml",
            scope,
            budget,
            |key, value, budget| {
                if key != b"w:id" {
                    return Ok(());
                }
                if insert {
                    budget.charge_item("DOCX open comment ranges")?;
                }
                let id = String::from_utf8_lossy(value).to_string();
                if insert {
                    self.open.insert(id);
                } else if !self.open.remove(&id) {
                    anyhow::bail!("extract_word: comment range {id} ended before it was opened");
                }
                Ok(())
            },
        )
    }
}
