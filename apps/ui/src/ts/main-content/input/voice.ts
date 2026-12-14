/**
 * WebView Voice Input & Real-Time Audio Frequency Visualizer
 * (`apps/ui/src/ts/main-content/input/voice.ts`).
 *
 * Combines `SpeechRecognition` / `webkitSpeechRecognition` for live dictation
 * with `AudioContext` + `AnalyserNode` (`getUserMedia`) so the mic button
 * animates in real time from the user's actual voice frequency spectrum.
 */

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

/**
 * Computes 4 normalized (`0.15..1.0`) frequency bar levels from an `AnalyserNode`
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
  private mediaStream: MediaStream | null = null;
  private audioCtx: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private freqBins: Uint8Array<ArrayBuffer> | null = null;
  private rafId: number | null = null;
  private active = false;
  private prefixText = "";
  private finalTranscript = "";

  public isActive(): boolean {
    return this.active;
  }

  public async toggle(callbacks: VoiceInputCallbacks): Promise<void> {
    if (this.active) {
      this.stop(callbacks);
      return;
    }
    await this.start(callbacks);
  }

  public async start(callbacks: VoiceInputCallbacks): Promise<void> {
    if (this.active) {
      return;
    }

    const RecognitionCtor = getSpeechRecognitionCtor();
    const hasMedia = Boolean(navigator.mediaDevices?.getUserMedia);
    if (!RecognitionCtor && !hasMedia) {
      callbacks.onError("Voice input is not supported in this WebView.");
      return;
    }

    this.active = true;
    const rawBase = callbacks.getBaseText();
    this.prefixText = rawBase.trim().length > 0 ? `${rawBase.trimEnd()} ` : "";
    this.finalTranscript = "";
    callbacks.onListeningChange(true);

    if (hasMedia) {
      try {
        this.mediaStream = await navigator.mediaDevices.getUserMedia({ audio: true });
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
        if (!RecognitionCtor) {
          this.stop(callbacks);
          callbacks.onError(
            err instanceof Error ? err.message : "Microphone permission denied.",
          );
          return;
        }
      }
    }

    if (RecognitionCtor && this.active) {
      try {
        const rec = new RecognitionCtor();
        rec.continuous = true;
        rec.interimResults = true;
        rec.lang = navigator.language || "en-US";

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
          const combined = `${this.prefixText}${this.finalTranscript}${interim}`.trimStart();
          callbacks.onTranscript(combined);
        };

        rec.onerror = (event) => {
          if (event.error !== "aborted" && event.error !== "no-speech") {
            callbacks.onError(`Voice recognition error: ${event.error}`);
          }
          if (event.error === "not-allowed" || event.error === "service-not-allowed") {
            this.stop(callbacks);
          }
        };

        rec.onend = () => {
          if (this.active) {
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
  }

  public stop(callbacks?: Pick<VoiceInputCallbacks, "onListeningChange" | "onFrequencyFrame">): void {
    const wasActive = this.active;
    this.active = false;

    if (this.rafId !== null) {
      window.cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }

    if (this.recognition) {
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

    if (wasActive && callbacks) {
      callbacks.onFrequencyFrame([0.2, 0.2, 0.2, 0.2]);
      callbacks.onListeningChange(false);
    }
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
