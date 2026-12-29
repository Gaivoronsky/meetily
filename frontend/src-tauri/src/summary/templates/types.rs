use serde::{Deserialize, Serialize};

/// Represents a single section in a meeting template
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateSection {
    /// Section title (e.g., "Summary", "Action Items")
    pub title: String,

    /// Instruction for the LLM on what to extract/include
    pub instruction: String,

    /// Format type: "paragraph", "list", or "string"
    pub format: String,

    /// Optional markdown formatting hint for list items (e.g., table structure)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_format: Option<String>,

    /// Alternative formatting hint
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example_item_format: Option<String>,
}

/// Represents a complete meeting template
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    /// Template display name
    pub name: String,

    /// Brief description of the template's purpose
    #[serde(default)]
    pub description: String,

    /// What the whole text should be, for example an e-mail. Without sections it is all that the model is told
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,

    /// List of sections in the template
    #[serde(default)]
    pub sections: Vec<TemplateSection>,

    /// Sections without information stay, for notes with a fixed form
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_empty_sections: bool,
}

impl Template {
    /// Validates the template structure
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Template name cannot be empty".to_string());
        }

        if self.sections.is_empty() && self.whole_instruction().is_none() {
            return Err("Template must have an instruction or at least one section".to_string());
        }

        for (i, section) in self.sections.iter().enumerate() {
            if section.title.is_empty() {
                return Err(format!("Section {} has empty title", i));
            }

            if section.instruction.is_empty() {
                return Err(format!("Section '{}' has empty instruction", section.title));
            }

            match section.format.as_str() {
                "paragraph" | "list" | "string" => {},
                other => return Err(format!(
                    "Section '{}' has invalid format '{}'. Must be 'paragraph', 'list', or 'string'",
                    section.title, other
                )),
            }
        }

        Ok(())
    }

    pub fn whole_instruction(&self) -> Option<&str> {
        self.instruction.as_deref().map(str::trim).filter(|instruction| !instruction.is_empty())
    }

    /// Generates a clean markdown template structure
    pub fn to_markdown_structure(&self) -> String {
        let mut markdown = String::from("# <Add Title here>\n\n");

        for section in &self.sections {
            markdown.push_str(&format!("**{}**\n\n", section.title));
        }

        markdown
    }

    /// Generates section-specific instructions for the LLM
    pub fn to_section_instructions(&self) -> String {
        let mut instructions = String::from(
            "- **For the main title (`# [AI-Generated Title]`):** Analyze the entire transcript and create a concise, descriptive title for the meeting.\n"
        );

        if let Some(instruction) = self.whole_instruction() {
            instructions.push_str(&format!("- **For everything below the title:** {}\n", instruction));
        }

        for section in &self.sections {
            instructions.push_str(&format!(
                "- **For the '{}' section:** {}.\n",
                section.title, section.instruction.trim().trim_end_matches('.')
            ));

            // Add item format instructions if present
            let item_format = section.item_format.as_ref()
                .or(section.example_item_format.as_ref());

            if let Some(format) = item_format {
                instructions.push_str(&format!(
                    "  - Items in this section should follow the format: `{}`.\n",
                    format
                ));
            } else {
                let form = match section.format.as_str() {
                    "list" => "a bullet list",
                    "string" => "one line",
                    _ => "text",
                };
                // The form had no effect before, so a file written by hand can ask for a list in a section with text
                instructions.push_str(&format!("  - Write it as {}, unless the instruction asks for another form.\n", form));
            }
        }

        instructions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_valid_template() {
        let template = Template {
            name: "Test Template".to_string(),
            description: "A test template".to_string(),
            instruction: None,
            keep_empty_sections: false,
            sections: vec![
                TemplateSection {
                    title: "Summary".to_string(),
                    instruction: "Provide a summary".to_string(),
                    format: "paragraph".to_string(),
                    item_format: None,
                    example_item_format: None,
                },
            ],
        };

        assert!(template.validate().is_ok());
    }

    #[test]
    fn test_validate_empty_name() {
        let template = Template {
            name: "".to_string(),
            description: "A test template".to_string(),
            instruction: None,
            keep_empty_sections: false,
            sections: vec![],
        };

        assert!(template.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_format() {
        let template = Template {
            name: "Test".to_string(),
            description: "Test".to_string(),
            instruction: None,
            keep_empty_sections: false,
            sections: vec![
                TemplateSection {
                    title: "Test".to_string(),
                    instruction: "Test".to_string(),
                    format: "invalid".to_string(),
                    item_format: None,
                    example_item_format: None,
                },
            ],
        };

        assert!(template.validate().is_err());
    }

    fn read(json: &str) -> Result<Template, String> {
        let template: Template = serde_json::from_str(json).map_err(|e| e.to_string())?;
        template.validate().map(|()| template)
    }

    #[test]
    fn a_template_can_be_one_instruction() {
        let mail = read(r#"{"name": "Mail", "instruction": "Write an e-mail to the client."}"#).unwrap();
        assert_eq!(mail.to_markdown_structure(), "# <Add Title here>\n\n");
        assert!(mail.to_section_instructions().ends_with("- **For everything below the title:** Write an e-mail to the client.\n"));
        assert!(read(r#"{"name": "Mail", "instruction": " "}"#).is_err());
        assert!(read(r#"{"name": " ", "instruction": "Write an e-mail"}"#).is_err());
    }

    #[test]
    fn a_file_from_before_stays_as_it_was() {
        let json = r#"{"name":"Old","description":"By hand","sections":[{"title":"Tasks","instruction":"Who does what.","format":"list","item_format":"| Owner | Task |"}]}"#;
        let old = read(json).unwrap();
        assert!(!old.keep_empty_sections);
        assert_eq!(serde_json::to_string(&old).unwrap(), json);
    }

    #[test]
    fn the_model_is_told_the_form_of_a_section() {
        let sections = ["paragraph", "list", "string"].map(|format| format!(r#"{{"title": "{format}", "instruction": "x.", "format": "{format}"}}"#)).join(",");
        let template = read(&format!(r#"{{"name": "All", "sections": [{sections}]}}"#)).unwrap();
        let instructions = template.to_section_instructions();
        for (format, form) in [("paragraph", "text"), ("list", "a bullet list"), ("string", "one line")] {
            assert!(instructions.contains(&format!("'{format}' section:** x.\n  - Write it as {form}, unless the instruction asks")), "{instructions}");
        }
    }
}
