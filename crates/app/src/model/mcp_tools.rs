//! The list of what Beeper's MCP server offers, opened from the settings.
//! It follows `showToolsCatalog` in the Electron app's `modals.js`.

pub const BUTTON: &str = "Show available MCP tools";
pub const TITLE: &str = "Beeper MCP tools";
pub const LOADING: &str = "Loading MCP tools\u{2026}";
pub const NONE: &str = "Beeper reported no MCP tools.";
pub const CLOSE: &str = "Close";

/// One tool: its name and what it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// Empty when the tool has none.
    pub description: String,
}

/// The rows for the tools Beeper named.
pub fn rows(tools: &[bb_core::mcp::Tool]) -> Vec<Row> {
    tools
        .iter()
        .map(|tool| Row {
            name: if tool.name.is_empty() {
                "(unnamed)".to_owned()
            } else {
                tool.name.clone()
            },
            description: tool.description.trim().to_owned(),
        })
        .collect()
}

/// The line above the list.
pub fn heading(count: usize) -> String {
    format!("{count} tools exposed by Beeper\u{2019}s MCP server:")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::mcp::Tool;
    use serde_json::json;

    #[test]
    fn a_tool_is_shown_by_its_name_and_what_it_is_for() {
        let tool = |name: &str, description: &str| Tool {
            name: name.to_owned(),
            title: String::new(),
            description: description.to_owned(),
            input_schema: json!({}),
        };
        assert_eq!(
            rows(&[
                tool("search_messages", "Search every chat."),
                tool("", "  ")
            ]),
            [
                Row {
                    name: "search_messages".to_owned(),
                    description: "Search every chat.".to_owned()
                },
                Row {
                    name: "(unnamed)".to_owned(),
                    description: String::new()
                },
            ]
        );
        assert_eq!(heading(7), "7 tools exposed by Beeper\u{2019}s MCP server:");
    }
}
