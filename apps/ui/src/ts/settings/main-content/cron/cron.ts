/** Desktop Work view for creating, editing and inspecting recurring tasks. */
import { appState } from "../../../shared/state.js";
import {
  deleteJob,
  listConnectors,
  listJobs,
  listModels,
  previewJob,
  saveJob,
  type Job,
} from "./ipc.js";
import { readRecurrence, writeRecurrence } from "./recurrence.js";

const starterTasks = [
  [
    "Workspace summary",
    "Summarize recent changes in this workspace and flag unresolved work.",
    "1-5",
  ],
  ["Weekly planning", "Review open work in this workspace and draft priorities for the week.", "1"],
  ["Industry brief", "Summarize noteworthy industry news with sources.", "*"],
];

function button(label: string, action: () => void): HTMLButtonElement {
  const element = document.createElement("button");
  element.type = "button";
  element.textContent = label;
  element.addEventListener("click", action);
  return element;
}

function dateLabel(value: string, timezone: string | null): string {
  try {
    return new Intl.DateTimeFormat(undefined, {
      dateStyle: "medium",
      timeStyle: "short",
      timeZone: timezone ?? undefined,
    }).format(new Date(value));
  } catch {
    return value;
  }
}

export function renderCronPanel(hostEl: HTMLElement, desktop: boolean): () => void {
  if (!desktop) {
    const notice = document.createElement("p");
    notice.textContent = "Schedule is available on Operon Desktop.";
    hostEl.replaceChildren(notice);
    return () => notice.remove();
  }
  const template = document.querySelector<HTMLTemplateElement>("#settings-cron-template")!;
  const view = template.content.firstElementChild!.cloneNode(true) as HTMLElement;
  hostEl.replaceChildren(view);
  const dialog = view.querySelector<HTMLDialogElement>("#cron-dialog")!;
  const form = view.querySelector<HTMLFormElement>("#cron-form")!;
  const search = view.querySelector<HTMLInputElement>("#cron-search")!;
  const results = view.querySelector<HTMLElement>("#cron-jobs")!;
  const status = view.querySelector<HTMLElement>("#cron-status")!;
  const formStatus = view.querySelector<HTMLElement>("#cron-form-status")!;
  const submit = view.querySelector<HTMLButtonElement>("#cron-save")!;
  const field = <T extends HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(
    name: string,
  ) => form.elements.namedItem(name) as T;
  let jobs: Job[] = [];
  let loaded = false;
  let request = 0;
  let editId: string | null = null;
  let deleting: string | null = null;
  let signature = "";
  let previewTimer: number | undefined;
  let previewRequest = 0;

  function scheduleExpression(): string {
    return writeRecurrence(field("repeat").value, field("time").value, field("schedule").value);
  }

  function queuePreview(): void {
    const preview = view.querySelector<HTMLElement>("#cron-preview")!;
    const current = ++previewRequest;
    window.clearTimeout(previewTimer);
    preview.textContent = "";
    const expression = scheduleExpression();
    const timezone = field("timezone").value;
    if (!expression || !timezone) return;
    previewTimer = window.setTimeout(() => {
      void previewJob(expression, timezone)
        .then(({ next_run_at }) => {
          if (dialog.open && current === previewRequest) {
            preview.textContent = "Next run " + dateLabel(next_run_at, timezone);
          }
        })
        .catch((error: unknown) => {
          if (dialog.open && current === previewRequest) preview.textContent = String(error);
        });
    }, 300);
  }

  function syncTiming(): void {
    const custom = field("repeat").value === "custom";
    view.querySelector<HTMLElement>("#cron-time-field")!.hidden = custom;
    view.querySelector<HTMLElement>("#cron-expression-field")!.hidden = !custom;
    field<HTMLInputElement>("time").required = !custom;
    field<HTMLInputElement>("schedule").required = custom;
  }

  function syncDelivery(): void {
    const selected = Boolean(field("connector_id").value);
    view.querySelector<HTMLElement>("#cron-target-field")!.hidden = !selected;
    field<HTMLInputElement>("target_id").required = selected;
  }

  function openEditor(job?: Job, preset?: string[]): void {
    editId = job?.id ?? null;
    const recurrence = job
      ? readRecurrence(job.schedule)
      : { repeat: preset?.[2] ?? "*", time: "09:00" };
    field("name").value = job?.name ?? preset?.[0] ?? "";
    field("prompt").value = job?.prompt ?? preset?.[1] ?? "";
    field("repeat").value = recurrence.repeat;
    field("time").value = recurrence.time;
    field("schedule").value = job?.schedule ?? "";
    field("timezone").value =
      job?.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone ?? "UTC";
    field("workspace_dir").value = job
      ? (job.workspace_dir ?? "")
      : (appState.getActiveWorkspaceDir() ?? "");
    field<HTMLInputElement>("enabled").checked = job?.enabled ?? true;
    view.querySelector<HTMLElement>("#cron-dialog-title")!.textContent = job
      ? "Edit task"
      : "Schedule a task";
    submit.textContent = job ? "Save changes" : "Create task";
    formStatus.textContent = "";
    syncTiming();
    const select = field<HTMLSelectElement>("connector_id");
    const destination = job?.delivery?.connector_id;
    select.replaceChildren(new Option("In Operon", ""));
    if (destination) select.add(new Option(destination, destination, true, true));
    field("target_id").value = job?.delivery?.target_id ?? "";
    syncDelivery();
    const model = field<HTMLSelectElement>("model");
    const savedModel = job?.model_selection;
    model.replaceChildren(new Option("Work default", ""));
    if (savedModel) {
      model.add(new Option(savedModel.model, JSON.stringify(savedModel), true, true));
    }
    dialog.showModal();
    queuePreview();
    void listModels()
      .then(({ providers }) => {
        if (!dialog.open || editId !== (job?.id ?? null)) return;
        for (const provider of providers.filter((entry) => entry.configured)) {
          for (const available of provider.models) {
            const value = JSON.stringify({ provider: provider.id, model: available.id });
            if (![...model.options].some((option) => option.value === value)) {
              model.add(new Option(provider.label + " ? " + available.label, value));
            }
          }
        }
      })
      .catch((error: unknown) => {
        if (dialog.open) formStatus.textContent = String(error);
      });
    void listConnectors()
      .then((ids) => {
        if (!dialog.open || editId !== (job?.id ?? null)) return;
        for (const id of ids) {
          if (![...select.options].some((option) => option.value === id)) {
            select.add(new Option(id, id));
          }
        }
      })
      .catch((error: unknown) => {
        if (dialog.open) formStatus.textContent = String(error);
      });
  }

  function render(): void {
    results.replaceChildren();
    if (!loaded) return;
    const query = search.value.trim().toLowerCase();
    const filtered = jobs.filter((job) =>
      [job.name, job.prompt].some((text) => text.toLowerCase().includes(query)),
    );
    if (filtered.length === 0) {
      const heading = document.createElement("h2");
      heading.textContent = query ? "No matching tasks" : "Schedule a recurring task";
      results.append(heading);
      if (!query) {
        const templates = document.createElement("div");
        templates.className = "cron-templates";
        for (const preset of starterTasks) {
          const card = button(preset[0]!, () => openEditor(undefined, preset));
          const summary = document.createElement("span");
          summary.textContent = preset[1]!;
          card.append(summary);
          templates.append(card);
        }
        results.append(templates);
      }
      return;
    }
    for (const job of filtered) {
      const row = document.createElement("article");
      row.className = "cron-job";
      const details = document.createElement("div");
      const title = document.createElement("h2");
      title.textContent = job.name;
      const summary = document.createElement("p");
      summary.textContent = job.prompt;
      const timing = document.createElement("p");
      timing.textContent = !job.enabled
        ? "Paused"
        : job.next_run_at
          ? "Next run " + dateLabel(job.next_run_at, job.timezone) + " ? " + job.timezone
          : "Edit this task to set its schedule and time zone";
      details.append(title, summary, timing);
      if (job.last_status) {
        const labels: Record<string, string> = {
          ok: "Completed",
          failed: "Failed",
          running: "Running",
          needs_input: "Needs input",
          timed_out: "Timed out",
          interrupted: "Interrupted",
          delivery_failed: "Completed ? delivery failed",
        };
        const result = document.createElement("p");
        result.textContent = "Last run ? " + (labels[job.last_status] ?? job.last_status);
        details.append(result);
      }
      const actions = document.createElement("div");
      actions.className = "cron-actions";
      if (job.last_session_id) {
        actions.append(
          button("Open last run", () => {
            appState.setSettingsOpen(false);
            appState.selectSession(job.last_session_id, job.workspace_dir);
          }),
        );
      }
      actions.append(button("Edit", () => openEditor(job)));
      const remove = button(deleting === job.id ? "Confirm deletion" : "Delete", () => {
        if (deleting !== job.id) {
          deleting = job.id;
          render();
          results.querySelector<HTMLButtonElement>("[data-confirm-delete]")?.focus();
          return;
        }
        remove.disabled = true;
        void deleteJob(job.id)
          .then(() => {
            deleting = null;
            return refresh();
          })
          .catch((error: unknown) => {
            status.textContent = String(error);
            remove.disabled = false;
          });
      });
      remove.className = "cron-danger";
      if (deleting === job.id) {
        remove.dataset.confirmDelete = "";
        actions.append(
          button("Cancel deletion", () => {
            deleting = null;
            render();
          }),
        );
      }
      actions.append(remove);
      row.append(details, actions);
      results.append(row);
    }
  }

  async function refresh(): Promise<void> {
    const current = ++request;
    try {
      const response = await listJobs();
      if (current !== request || !view.isConnected) return;
      const next = JSON.stringify(response.jobs);
      status.textContent = "";
      if (loaded && next === signature) return;
      loaded = true;
      signature = next;
      jobs = response.jobs;
      render();
    } catch (error) {
      if (current === request && view.isConnected) status.textContent = String(error);
    }
  }

  view.querySelector("#cron-add")!.addEventListener("click", () => openEditor());
  view.querySelector("#cron-cancel")!.addEventListener("click", () => dialog.close());
  field("connector_id").addEventListener("change", syncDelivery);
  field("repeat").addEventListener("change", () => {
    syncTiming();
    queuePreview();
  });
  for (const name of ["time", "schedule", "timezone"])
    field(name).addEventListener("input", queuePreview);
  search.addEventListener("input", () => {
    deleting = null;
    render();
  });
  dialog.addEventListener("cancel", (event) => {
    if (submit.disabled) event.preventDefault();
  });
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    formStatus.textContent = "";
    submit.disabled = true;
    const cancel = view.querySelector<HTMLButtonElement>("#cron-cancel")!;
    cancel.disabled = true;
    void saveJob(editId, {
      model_selection: field("model").value
        ? (JSON.parse(field("model").value) as Job["model_selection"])
        : null,
      name: field("name").value,
      prompt: field("prompt").value,
      schedule: writeRecurrence(
        field("repeat").value,
        field("time").value,
        field("schedule").value,
      ),
      timezone: field("timezone").value,
      workspace_dir: field("workspace_dir").value || null,
      enabled: field<HTMLInputElement>("enabled").checked,
      delivery: field("connector_id").value
        ? {
            connector_id: field("connector_id").value,
            target_id: field("target_id").value,
          }
        : null,
    })
      .then(() => {
        dialog.close();
        return refresh();
      })
      .catch((error: unknown) => {
        formStatus.textContent = String(error);
      })
      .finally(() => {
        submit.disabled = false;
        cancel.disabled = false;
      });
  });
  status.textContent = "Loading scheduled tasks?";
  void refresh();
  const timer = window.setInterval(() => {
    void refresh();
  }, 4000);
  // Settings owns the panel lifetime, including polling and editor cleanup.
  return () => {
    ++request;
    window.clearInterval(timer);
    window.clearTimeout(previewTimer);
    dialog.close();
    view.remove();
  };
}
