/**
 * WhatsApp Multi-Device Channel View (`channels/whatsapp/whatsapp.ts`).
 */

import type { ChannelsConfig, HostKind } from "../../../../shared/types.js";
import { createTextField } from "../../../dom.js";
import { requestWhatsAppPairingIpc } from "../ipc.js";
import { renderStandardChannelDetailView } from "../sharedForm.js";
import type { ChannelDescriptor } from "../types.js";

function showWhatsAppPairingModal(mode: "qr" | "code"): void {
  const overlay = document.createElement("div");
  overlay.className = "dialog-overlay";
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");

  const card = document.createElement("div");
  card.className = "dialog-card channel-pairing-modal-card";

  const body = document.createElement("div");
  body.className = "dialog-body";

  const titleEl = document.createElement("h3");
  titleEl.className = "dialog-title";
  titleEl.textContent = mode === "qr" ? "Scan WhatsApp QR Code" : "WhatsApp Pairing Code";
  body.appendChild(titleEl);

  const steps = document.createElement("div");
  steps.className = "channel-pairing-steps";
  const lines =
    mode === "qr"
      ? [
          "1. Open WhatsApp on your phone.",
          "2. Go to Settings -> Linked Devices -> Link a Device.",
          "3. Scan the QR code below.",
        ]
      : [
          "1. Open WhatsApp on your phone.",
          "2. Go to Settings -> Linked Devices -> Link with phone number instead.",
          "3. Enter the 8-character code shown below.",
        ];
  for (const line of lines) {
    const p = document.createElement("div");
    p.textContent = line;
    steps.appendChild(p);
  }
  body.appendChild(steps);

  const stage = document.createElement("div");
  stage.className = "channel-pairing-stage";
  stage.textContent = "Generating pairing payload...";
  body.appendChild(stage);

  const footer = document.createElement("div");
  footer.className = "dialog-footer";
  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "dialog-btn dialog-btn-confirm";
  closeBtn.textContent = "Close";
  footer.appendChild(closeBtn);

  card.appendChild(body);
  card.appendChild(footer);
  overlay.appendChild(card);
  document.body.appendChild(overlay);

  const cleanup = () => {
    window.removeEventListener("keydown", onKeydown);
    overlay.remove();
  };
  const onKeydown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      cleanup();
    }
  };
  window.addEventListener("keydown", onKeydown);
  closeBtn.addEventListener("click", cleanup);
  overlay.addEventListener("click", (e) => {
    if (e.target === overlay) cleanup();
  });

  void requestWhatsAppPairingIpc(mode)
    .then((res) => {
      stage.replaceChildren();
      if (mode === "qr" && res.qr_svg_data_uri) {
        const img = document.createElement("img");
        img.className = "channel-pairing-qr-img";
        img.src = res.qr_svg_data_uri;
        img.alt = "WhatsApp QR Code";
        stage.appendChild(img);
      } else {
        const codeEl = document.createElement("span");
        codeEl.className = "channel-pairing-code";
        codeEl.textContent = res.pairing_code ?? "OPRN-0000";
        stage.appendChild(codeEl);
      }
    })
    .catch((err) => {
      stage.textContent = `Pairing failed: ${err instanceof Error ? err.message : String(err)}`;
    });
}

export function renderWhatsAppChannel(opts: {
  container: HTMLElement;
  channels: ChannelsConfig;
  descriptor: ChannelDescriptor;
  host: HostKind;
  onBack: () => void;
  onRerender: () => void;
}): void {
  const { channels } = opts;
  const sessionDirField = createTextField({
    value: channels.whatsapp.session_data_dir || "~/.operon/sessions/whatsapp/.auth",
    placeholder: "~/.operon/sessions/whatsapp/.auth",
    mono: true,
    ariaLabel: "WhatsApp auth directory",
    onInput: (val) => {
      channels.whatsapp.session_data_dir = val.trim();
    },
  });

  const qrBtn = document.createElement("button");
  qrBtn.type = "button";
  qrBtn.className = "settings-btn-secondary";
  const qrIcon = document.createElement("span");
  qrIcon.className = "ui-icon icon-settings-qr";
  qrIcon.setAttribute("aria-hidden", "true");
  const qrText = document.createElement("span");
  qrText.textContent = "Scan QR Code";
  qrBtn.appendChild(qrIcon);
  qrBtn.appendChild(qrText);
  qrBtn.addEventListener("click", () => showWhatsAppPairingModal("qr"));

  const codeBtn = document.createElement("button");
  codeBtn.type = "button";
  codeBtn.className = "settings-btn-secondary";
  const codeIcon = document.createElement("span");
  codeIcon.className = "ui-icon icon-settings-key";
  codeIcon.setAttribute("aria-hidden", "true");
  const codeText = document.createElement("span");
  codeText.textContent = "Pairing Code";
  codeBtn.appendChild(codeIcon);
  codeBtn.appendChild(codeText);
  codeBtn.addEventListener("click", () => showWhatsAppPairingModal("code"));

  renderStandardChannelDetailView({
    ...opts,
    extraRows: [
      {
        title: "Local Auth Directory",
        description: "Device-bound multi-device keys (local-only, never synced to Drive)",
        control: sessionDirField.wrapper,
      },
    ],
    extraActionButtons: [qrBtn, codeBtn],
  });
}
