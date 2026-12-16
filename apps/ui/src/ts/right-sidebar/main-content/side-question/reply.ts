/** Render Side Chat replies with the main conversation's WorkGroup component. */
import { syncWorkGroupElement } from "../../../main-content/messages/asistant/work-group/work-group.js";
import { renderMarkdownIntoElement } from "../../../main-content/messages/markdown/markdown.js";
import { isSideTurnActive } from "./state.js";
import type { SideQuestionTurn } from "./types.js";

type Orb = ReturnType<typeof syncWorkGroupElement>["orbRenderer"];
interface GroupView {
  element: HTMLElement | null;
  expanded: boolean;
  itemExpanded: boolean;
  orb: Orb;
  refresh: () => void;
}

const groups = new WeakMap<HTMLElement, GroupView>();
let activeGroup: GroupView | undefined;

export function suspendSideChatWorkGroup(): void {
  activeGroup?.orb?.destroy();
  activeGroup?.element?.querySelector(".work-group-orb-container")?.remove();
  if (activeGroup) activeGroup.orb = null;
  activeGroup = undefined;
}

export function renderSideReply(container: HTMLElement, turn: SideQuestionTurn): void {
  const working = isSideTurnActive(turn) && !turn.responseMarkdown;
  let group = groups.get(container);
  if (working || turn.thinking) {
    if (!group) {
      group = { element: null, expanded: false, itemExpanded: false, orb: null, refresh: () => {} };
      groups.set(container, group);
    }
    const current = group;
    current.refresh = () => {
      const view = syncWorkGroupElement(
        current.element,
        {
          is_active: working,
          is_expanded: current.expanded,
          elapsed_secs:
            turn.thinkingElapsedSecs ??
            (working ? Math.floor((Date.now() - turn.createdAtMs) / 1000) : 0),
          items: turn.thinking
            ? [
                {
                  kind: "thinking",
                  thinking_text: turn.thinking,
                  is_expanded: current.itemExpanded,
                },
              ]
            : [],
        },
        () => {
          current.expanded = !current.expanded;
          current.refresh();
        },
        () => {
          current.itemExpanded = !current.itemExpanded;
          current.refresh();
        },
        current.orb,
      );
      if (!current.element) container.prepend(view.element);
      current.element = view.element;
      current.orb = view.orbRenderer;
      if (working) activeGroup = current;
    };
    current.refresh();
  } else if (group?.element) {
    if (activeGroup === group) suspendSideChatWorkGroup();
    group.element.remove();
    groups.delete(container);
  }

  const output = container.querySelector<HTMLElement>(".side-question-answer")!;
  const signature = `${turn.status}:${turn.responseMarkdown}`;
  if (output.dataset.signature === signature) return;
  output.dataset.signature = signature;
  output.replaceChildren();
  if (turn.status === "error") {
    const error = document.createElement("div");
    error.className = "side-question-error-note";
    error.textContent = turn.responseMarkdown;
    output.append(error);
    return;
  }
  if (turn.responseMarkdown) {
    const markdown = document.createElement("div");
    markdown.className = "markdown-body side-question-markdown";
    renderMarkdownIntoElement(markdown, turn.responseMarkdown, {
      renderMath: !isSideTurnActive(turn),
    });
    output.append(markdown);
  }
  if (turn.status === "cancelled") {
    const stopped = document.createElement("div");
    stopped.className = "side-question-status-note";
    stopped.textContent = "Stopped";
    output.append(stopped);
  }
}
