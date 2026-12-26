#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    CheckBox,
    RadioButton,
    Toggle,
    StaticText,
    Link,
    Image,
    Slider,
    LevelIndicator,
    ProgressIndicator,
    Group,
    Row,
    MenuItem,
    TabGroup,
    TextField,
    RadioGroup,
}

impl Role {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "button" | "buttonWithChildren" => Role::Button,
            "checkBox" | "checkbox" => Role::CheckBox,
            "radioButton" | "radio" => Role::RadioButton,
            "switch" => Role::Toggle,
            "staticText" | "staticTextValue" | "text" | "sensitive" => Role::StaticText,
            "link" => Role::Link,
            "image" => Role::Image,
            "slider" => Role::Slider,
            "levelIndicator" => Role::LevelIndicator,
            "progressIndicator" => Role::ProgressIndicator,
            "group" | "groupWithChildren" => Role::Group,
            "row" => Role::Row,
            "menuItem" => Role::MenuItem,
            "tabGroup" => Role::TabGroup,
            _ => return None,
        })
    }

    pub fn exposes_children(name: &str) -> bool {
        matches!(name, "groupWithChildren" | "buttonWithChildren" | "tabGroup")
    }

    pub fn holds_state(self) -> bool {
        matches!(self, Role::CheckBox | Role::RadioButton | Role::Toggle)
    }
}
