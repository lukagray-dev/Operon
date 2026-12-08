/**
 * Interactive Clarification Prompt Card (`ask_question`)
 * (`apps/ui/src/ts/main-content/messages/asistant/ask-card/ask-card.ts`).
 *
 * Per `docs/SYSTEM-PROMPT-AND-SESSIONS.md`:
 * - Displays 2–5 predefined option buttons
 * - Automatically appends a free-text `"Other (type your answer)"` input row
 * - Uses strict Monochrome + Liquid Glass styling and zero `innerHTML` string interpolation.
 */

import type { AskQuestionData } from "./types.js";

/** Creates the DOM element for an `ask_question` clarification card. */
export function createAskCardElement(
  data: AskQuestionData,
  onAnswer: (answer: string) => Promise<void>,
): HTMLElement {
  const card = document.createElement("div");
  card.className = "ask-card";
  card.setAttribute("data-ask-id", data.request_id);

  const header = document.createElement("div");
  header.className = "ask-card-header";

  const iconWrap = document.createElement("span");
  iconWrap.className = "ui-icon icon-ask-card";
  iconWrap.setAttribute("aria-hidden", "true");
  header.appendChild(iconWrap);

  const title = document.createElement("span");
  title.className = "ask-card-title";
  title.textContent = data.subagent_session_id
    ? "Subagent Clarification Requested"
    : "Clarification Requested";
  header.appendChild(title);
  card.appendChild(header);

  const body = document.createElement("div");
  body.className = "ask-card-body";

  const questionEl = document.createElement("div");
  questionEl.className = "ask-card-question";
  questionEl.textContent = data.question;
  body.appendChild(questionEl);

  if (data.is_answered && data.answer) {
    body.appendChild(buildAnsweredStatusRow(data.answer));
    card.appendChild(body);
    return card;
  }

  const optionsContainer = document.createElement("div");
  optionsContainer.className = "ask-card-options";

  const setDisabled = (disabled: boolean): void => {
    card
      .querySelectorAll<HTMLButtonElement | HTMLInputElement>(
        ".btn-ask-option, .btn-ask-submit, .input-ask-custom",
      )
      .forEach((el) => {
        el.disabled = disabled;
      });
  };

  const submitAnswer = async (selectedAnswer: string): Promise<void> => {
    const trimmed = selectedAnswer.trim();
    if (!trimmed) {
      return;
    }
    setDisabled(true);
    try {
      await onAnswer(trimmed);
      resolveAskCardElement(card, trimmed);
    } catch (err) {
      console.warn("[AskCard] Failed to submit answer:", err);
      setDisabled(false);
    }
  };

  for (const optionText of data.options) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn-ask-option";
    btn.textContent = optionText;
    btn.addEventListener("click", () => {
      void submitAnswer(optionText);
    });
    optionsContainer.appendChild(btn);
  }
  if (data.options.length > 0) {
    body.appendChild(optionsContainer);
  }

  // Always append the automatic free-text "Other" input per spec.
  const customRow = document.createElement("div");
  customRow.className = "ask-card-custom";

  const customInput = document.createElement("input");
  customInput.type = "text";
  customInput.className = "input-ask-custom";
  customInput.placeholder = "Other (type your answer)...";
  customInput.setAttribute("aria-label", "Other custom answer");

  const submitBtn = document.createElement("button");
  submitBtn.type = "button";
  submitBtn.className = "btn-ask-submit";
  submitBtn.textContent = "Submit";

  const handleCustomSubmit = (): void => {
    if (customInput.value.trim()) {
      void submitAnswer(customInput.value);
    }
  };

  submitBtn.addEventListener("click", handleCustomSubmit);
  customInput.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      handleCustomSubmit();
    }
  });

  customRow.appendChild(customInput);
  customRow.appendChild(submitBtn);
  body.appendChild(customRow);

  card.appendChild(body);
  return card;
}

function buildAnsweredStatusRow(answer: string): HTMLElement {
  const statusEl = document.createElement("div");
  statusEl.className = "ask-card-status";

  const checkIcon = document.createElement("span");
  checkIcon.className = "ui-icon icon-ask-check";
  checkIcon.setAttribute("aria-hidden", "true");
  statusEl.appendChild(checkIcon);

  const textWrap = document.createElement("span");
  textWrap.textContent = "Answered: ";
  const strong = document.createElement("strong");
  strong.textContent = answer;
  textWrap.appendChild(strong);
  statusEl.appendChild(textWrap);
  return statusEl;
}

/** Transitions an active AskQuestion card into its answered state in-place. */
export function resolveAskCardElement(cardEl: HTMLElement, answer: string): void {
  const body = cardEl.querySelector(".ask-card-body");
  if (!body) {
    return;
  }
  body.querySelector(".ask-card-options")?.remove();
  body.querySelector(".ask-card-custom")?.remove();
  if (!body.querySelector(".ask-card-status")) {
    body.appendChild(buildAnsweredStatusRow(answer));
  }
}
