/// What happened in the search box this frame.
pub struct SearchInput {
    /// The text was edited.
    pub changed: bool,
    /// The user pressed Enter.
    pub submitted: bool,
}

/// A large, minimal text box.
pub fn search_bar(ui: &mut egui::Ui, query: &mut String, hint: &str, focus: bool) -> SearchInput {
    let response = ui.add(
        egui::TextEdit::singleline(query)
            .hint_text(hint)
            .font(crate::theme::body(22.0))
            .frame(false)
            .desired_width(f32::INFINITY),
    );
    if focus {
        response.request_focus();
    }
    // Underline
    let r = response.rect;
    ui.painter().hline(
        r.x_range(),
        r.bottom() + 4.0,
        egui::Stroke::new(1.5, ui.visuals().text_color().gamma_multiply(0.4)),
    );

    let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if submitted {
        // Keep typing after Enter.
        response.request_focus();
    }
    SearchInput {
        changed: response.changed(),
        submitted,
    }
}
