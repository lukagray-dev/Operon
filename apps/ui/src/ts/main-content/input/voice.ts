/**
 * Cross-Surface Voice Input & Real-Time Audio Frequency Visualizer
 * (`apps/ui/src/ts/main-content/input/voice.ts`).
 *
 * Strategy by host:
 * - `desktop` (Edge WebView2) & `vscode` (Electron WebView): Chromium WebViews ship
 *   without Google's proprietary Web Speech API key, so `webkitSpeechRecognition`
 *   fails immediately with `error: "network"`. Those surfaces route dictation
 *   through the native backend (`voice.start` / `voice.stop` + `voice.event`
 *   notifications) while still using WebView `getUserMedia` + `AnalyserNode` for
 *   the real-time 4-bar audio spectrum animation.
 * - `chrome` & `mobile`: Uses Web Speech (`SpeechRecognition` /
 *   `webkitSpeechRecognition`) first, and on `chrome` transparently falls back to
 *   the native `voice.start` bridge if Web Speech reports `network` or
 *   `service-not-allowed`.
 */

import { getRpc } from "../../shared/rpc.js";
import type {
  HostKind,
  VoiceEventNotification,
  VoiceStartResult,
} from "../../shared/types.js";

export interface VoiceInputCallbacks {
  getBaseText: () => string;
  onTranscript: (nextText: string) => void;
  onListeningChange: (listening: boolean) => void;
  onFrequencyFrame: (bars: [number, number, number, number]) => void;
  onError: (message: string) => void;
}

interface SpeechRecognitionAlternativeLike {
  transcript: string;
}

interface SpeechRecognitionResultLike {
  isFinal: boolean;
  0: SpeechRecognitionAlternativeLike;
}

interface SpeechRecognitionEventLike extends Event {
  resultIndex: number;
  results: ArrayLike<SpeechRecognitionResultLike>;
}

interface SpeechRecognitionErrorEventLike extends Event {
  error: string;
}

interface SpeechRecognitionLike extends EventTarget {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((event: SpeechRecognitionEventLike) => void) | null;
  onerror: ((event: SpeechRecognitionErrorEventLike) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
}

type SpeechRecognitionCtor = new () => SpeechRecognitionLike;

function getSpeechRecognitionCtor(): SpeechRecognitionCtor | null {
  if (typeof window === "undefined") {
    return null;
  }
  const win = window as unknown as {
    SpeechRecognition?: SpeechRecognitionCtor;
    webkitSpeechRecognition?: SpeechRecognitionCtor;
  };
  return win.SpeechRecognition ?? win.webkitSpeechRecognition ?? null;
}

function getSpeechLanguage(): string {
  if (typeof navigator !== "undefined" && navigator.language) {
    return navigator.language;
  }
  return "en-US";
}

function prefersNativeVoiceHost(host: HostKind): boolean {
  return host === "desktop" || host === "vscode";
}

function supportsNativeVoiceFallback(host: HostKind): boolean {
  return host === "desktop" || host === "vscode" || host === "chrome";
}

/**
 * Computes 4 normalized (`0.18..1.0`) frequency bar levels from an `AnalyserNode`
 * byte frequency buffer (`Uint8Array`).
 */
export function computeVoiceFrequencyBars(
  bins: Uint8Array,
): [number, number, number, number] {
  if (bins.length === 0) {
    return [0.2, 0.2, 0.2, 0.2];
  }
  const usable = Math.max(4, Math.min(bins.length, 24));
  const bandSize = Math.max(1, Math.floor(usable / 4));
  const bars: [number, number, number, number] = [0.2, 0.2, 0.2, 0.2];

  for (let b = 0; b < 4; b += 1) {
    let sum = 0;
    const start = b * bandSize;
    const end = Math.min(usable, start + bandSize);
    for (let i = start; i < end; i += 1) {
      sum += bins[i] ?? 0;
    }
    const avg = sum / Math.max(1, end - start);
    bars[b] = Math.min(1, Math.max(0.18, Number((avg / 180).toFixed(3))));
  }
  return bars;
}

export class WebViewVoiceController {
  private recognition: SpeechRecognitionLike | null = null;
  private nativeUnsub: (() => void) | null = null;
  private nativeActive = false;
  private mediaStream: MediaStream | null = null;
  private audioCtx: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private freqBins: Uint8Array<ArrayBuffer> | null = null;
  private rafId: number | null = null;
  private active = false;
  private prefixText = "";
  private finalTranscript = "";
  private interimTranscript = "";

  public isActive(): boolean {
    return this.active;
  }

  public async toggle(
    callbacks: VoiceInputCallbacks,
    host: HostKind = "desktop",
  ): Promise<void> {
    if (this.active) {
      this.stop(callbacks);
      return;
    }
    await this.start(callbacks, host);
  }

  public async start(
    callbacks: VoiceInputCallbacks,
    host: HostKind = "desktop",
  ): Promise<void> {
    if (this.active) {
      return;
    }

    const RecognitionCtor = getSpeechRecognitionCtor();
    const canTryNative = supportsNativeVoiceFallback(host);
    const hasMedia =
      typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia);

    if (!RecognitionCtor && !canTryNative) {
      callbacks.onError("Voice input is not supported in this WebView.");
      return;
    }

    this.active = true;
    const rawBase = callbacks.getBaseText();
    this.prefixText = rawBase.trim().length > 0 ? `${rawBase.trimEnd()} ` : "";
    this.finalTranscript = "";
    this.interimTranscript = "";
    callbacks.onListeningChange(true);

    if (!this.active) {
      return;
    }

    // Desktop (Edge WebView2) and VS Code (Electron) do not ship Google Web Speech keys;
    // route directly through the native backend so dictation works offline with zero console errors.
    // On VS Code, Webview `getUserMedia` is often blocked by iframe permissions, while native
    // `voice.start` captures from the OS default microphone directly — so never abort native
    // voice if Webview `getUserMedia` is unavailable or denied.
    if (prefersNativeVoiceHost(host)) {
      if (hasMedia) {
        void this.startVisualizerMedia(callbacks);
      }
      const started = await this.startNativeRecognition(callbacks);
      if (!started && this.active) {
        this.stop(callbacks);
      }
      return;
    }

    if (hasMedia) {
      try {
        this.mediaStream = await navigator.mediaDevices.getUserMedia({ audio: true });
        if (!this.active) {
          this.releaseMediaResources();
          return;
        }
        const AudioCtx =
          window.AudioContext ||
          (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (AudioCtx && this.active) {
          this.audioCtx = new AudioCtx();
          const source = this.audioCtx.createMediaStreamSource(this.mediaStream);
          this.analyser = this.audioCtx.createAnalyser();
          this.analyser.fftSize = 64;
          this.analyser.smoothingTimeConstant = 0.65;
          source.connect(this.analyser);
          this.freqBins = new Uint8Array(new ArrayBuffer(this.analyser.frequencyBinCount));
          this.pumpFrequencyLoop(callbacks);
        }
      } catch (err) {
        if (!RecognitionCtor && !canTryNative) {
          callbacks.onError(
            err instanceof Error ? err.message : "Microphone permission denied.",
          );
          this.stop(callbacks);
          return;
        }
        // When microphone access itself is explicitly denied, fail fast before starting Web Speech.
        if (err instanceof DOMException && err.name === "NotAllowedError") {
          callbacks.onError("Microphone permission denied.");
          this.stop(callbacks);
          return;
        }
      }
    }

    if (!this.active) {
      return;
    }

    if (RecognitionCtor) {
      this.startWebSpeechRecognition(RecognitionCtor, callbacks, canTryNative);
      return;
    }

    if (canTryNative) {
      await this.startNativeRecognition(callbacks);
      return;
    }

    callbacks.onError("Voice input is not supported in this browser.");
    this.stop(callbacks);
  }

  private async startVisualizerMedia(callbacks: VoiceInputCallbacks): Promise<void> {
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      if (!this.active) {
        for (const track of stream.getTracks()) {
          track.stop();
        }
        return;
      }
      this.mediaStream = stream;
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (AudioCtx && this.active) {
        this.audioCtx = new AudioCtx();
        const source = this.audioCtx.createMediaStreamSource(stream);
        this.analyser = this.audioCtx.createAnalyser();
        this.analyser.fftSize = 64;
        this.analyser.smoothingTimeConstant = 0.65;
        source.connect(this.analyser);
        this.freqBins = new Uint8Array(new ArrayBuffer(this.analyser.frequencyBinCount));
        this.pumpFrequencyLoop(callbacks);
      }
    } catch {
      // VS Code Webview iframes may deny `getUserMedia`; native dictation still runs cleanly
      // via `voice.start` and pulses frequency bars on incoming transcript events.
    }
  }

  private async startNativeRecognition(callbacks: VoiceInputCallbacks): Promise<boolean> {
    let rpc;
    try {
      rpc = getRpc();
    } catch (err) {
      callbacks.onError(
        err instanceof Error ? err.message : "Native voice backend is unavailable.",
      );
      this.stop(callbacks);
      return false;
    }

    this.clearNativeSubscription();
    this.nativeUnsub = rpc.onNotification<VoiceEventNotification>("voice.event", (evt) => {
      if (!this.active || !this.nativeActive) {
        return;
      }
      switch (evt.kind) {
        case "ready": {
          if (!this.analyser) {
            callbacks.onFrequencyFrame([0.28, 0.42, 0.36, 0.24]);
          }
          break;
        }
        case "interim": {
          this.interimTranscript = evt.text?.trim() ?? "";
          if (!this.analyser) {
            callbacks.onFrequencyFrame([0.45, 0.78, 0.64, 0.4]);
          }
          const combined =
            `${this.prefixText}${this.finalTranscript}${this.interimTranscript}`.trimStart();
          callbacks.onTranscript(combined);
          break;
        }
        case "final": {
          const piece = evt.text?.trim() ?? "";
          if (piece) {
            this.finalTranscript += `${piece} `;
          }
          this.interimTranscript = "";
          if (!this.analyser) {
            callbacks.onFrequencyFrame([0.3, 0.46, 0.38, 0.26]);
          }
          const combined = `${this.prefixText}${this.finalTranscript}`.trim();
          callbacks.onTranscript(combined);
          break;
        }
        case "error": {
          callbacks.onError(evt.message || "Native voice recognition error.");
          this.stop(callbacks);
          break;
        }
        case "ended": {
          if (this.active) {
            this.stop(callbacks);
          }
          break;
        }
      }
    });

    try {
      const res = await rpc.call<VoiceStartResult>("voice.start", {
        lang: getSpeechLanguage(),
      });
      if (!this.active) {
        this.clearNativeSubscription();
        if (res.supported) {
          void rpc.call("voice.stop", {}).catch(() => {});
        }
        return false;
      }
      if (!res.supported) {
        this.clearNativeSubscription();
        if (res.reason) {
          callbacks.onError(res.reason);
        }
        return false;
      }
      this.nativeActive = true;
      if (!this.analyser) {
        callbacks.onFrequencyFrame([0.28, 0.42, 0.36, 0.24]);
      }
      return true;
    } catch (err) {
      this.clearNativeSubscription();
      callbacks.onError(
        err instanceof Error ? err.message : "Failed to start native voice recognition.",
      );
      this.stop(callbacks);
      return false;
    }
  }

  private startWebSpeechRecognition(
    RecognitionCtor: SpeechRecognitionCtor,
    callbacks: VoiceInputCallbacks,
    allowNativeFallback: boolean,
  ): void {
    try {
      const rec = new RecognitionCtor();
      rec.continuous = true;
      rec.interimResults = true;
      rec.lang = getSpeechLanguage();

      rec.onresult = (event) => {
        let interim = "";
        for (let i = event.resultIndex; i < event.results.length; i += 1) {
          const result = event.results[i];
          const piece = result?.[0]?.transcript ?? "";
          if (result?.isFinal) {
            this.finalTranscript += piece;
          } else {
            interim += piece;
          }
        }
        this.interimTranscript = interim;
        const combined = `${this.prefixText}${this.finalTranscript}${interim}`.trimStart();
        callbacks.onTranscript(combined);
      };

      rec.onerror = (event) => {
        if (
          allowNativeFallback &&
          (event.error === "network" || event.error === "service-not-allowed")
        ) {
          this.clearWebSpeechInstance();
          void this.startNativeRecognition(callbacks).then((started) => {
            if (!started && this.active) {
              this.stop(callbacks);
            }
          });
          return;
        }

        if (event.error !== "aborted" && event.error !== "no-speech") {
          const friendly =
            event.error === "network"
              ? "Speech service unavailable (network error)."
              : `Voice recognition error: ${event.error}`;
          callbacks.onError(friendly);
          this.stop(callbacks);
        }
      };

      rec.onend = () => {
        if (this.active && !this.nativeActive) {
          this.stop(callbacks);
        }
      };

      this.recognition = rec;
      rec.start();
    } catch (err) {
      this.stop(callbacks);
      callbacks.onError(
        err instanceof Error ? err.message : "Failed to start voice recognition.",
      );
    }
  }

  public stop(callbacks?: Pick<VoiceInputCallbacks, "onListeningChange" | "onFrequencyFrame">): void {
    const wasActive = this.active;
    this.active = false;

    if (this.rafId !== null && typeof window !== "undefined") {
      window.cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }

    this.clearWebSpeechInstance();
    this.clearNativeSubscription();

    if (this.nativeActive) {
      this.nativeActive = false;
      try {
        void getRpc().call("voice.stop", {}).catch(() => {});
      } catch {
        // Ignore when RpcClient is uninitialized (e.g., isolated unit test teardown).
      }
    }

    this.releaseMediaResources();

    if (wasActive && callbacks) {
      callbacks.onFrequencyFrame([0.2, 0.2, 0.2, 0.2]);
      callbacks.onListeningChange(false);
    }
  }

  private clearWebSpeechInstance(): void {
    if (!this.recognition) {
      return;
    }
    try {
      this.recognition.onresult = null;
      this.recognition.onerror = null;
      this.recognition.onend = null;
      this.recognition.stop();
    } catch {
      // Ignore already-stopped recognition instances.
    }
    this.recognition = null;
  }

  private clearNativeSubscription(): void {
    if (this.nativeUnsub) {
      this.nativeUnsub();
      this.nativeUnsub = null;
    }
  }

  private releaseMediaResources(): void {
    if (this.mediaStream) {
      for (const track of this.mediaStream.getTracks()) {
        track.stop();
      }
      this.mediaStream = null;
    }

    if (this.audioCtx) {
      void this.audioCtx.close().catch(() => {});
      this.audioCtx = null;
    }
    this.analyser = null;
    this.freqBins = null;
  }

  private pumpFrequencyLoop(callbacks: VoiceInputCallbacks): void {
    if (!this.active || !this.analyser || !this.freqBins) {
      return;
    }
    this.analyser.getByteFrequencyData(this.freqBins);
    callbacks.onFrequencyFrame(computeVoiceFrequencyBars(this.freqBins));
    this.rafId = window.requestAnimationFrame(() => this.pumpFrequencyLoop(callbacks));
  }
}
