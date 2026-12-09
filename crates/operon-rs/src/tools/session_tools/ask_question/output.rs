//! Pure raw-text formatter for `ask_question` responses (`docs/TOOLS-AND-RESEARCH.md` §3.7).

/// Formats the user's selected choice or custom `"Other"` answer into the raw-text
/// `ToolResult.content` returned to the LLM.
#[must_use]
pub fn format_user_answer(question: &str, answer: &str) -> String {
    format!(
        "=== User Answer ===\nQuestion: {}\nSelected: {}",
        question.trim(),
        answer.trim()
    )
}
