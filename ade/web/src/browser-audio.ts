import { translate } from "./internationalization";
import { recordingName, type VoiceIpc } from "./voice";

// The paired browser only records its own microphone. It never asks the host to open one.
export function safeMicrophoneOrigin({ protocol, hostname }: Pick<Location, "protocol" | "hostname">, secure: boolean) {
  return (
    secure &&
    (protocol === "https:" || (protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(hostname)))
  );
}

export function browserRecorderAvailable() {
  return (
    typeof window !== "undefined" &&
    safeMicrophoneOrigin(window.location, window.isSecureContext) &&
    typeof navigator.mediaDevices?.getUserMedia === "function" &&
    typeof MediaRecorder === "function" &&
    typeof AudioContext === "function"
  );
}

// RIFF/WAVE PCM16, mono. Never send the browser's opaque recording container.
export function wave(samples: Float32Array, rate: number) {
  const result = new ArrayBuffer(44 + 2 * samples.length);
  const view = new DataView(result);
  const tag = (i: number, text: string) => new Uint8Array(result, i, text.length).set(new TextEncoder().encode(text));
  tag(0, "RIFF");
  view.setUint32(4, result.byteLength - 8, true);
  tag(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  tag(36, "data");
  view.setUint32(40, samples.length * 2, true);
  for (let i = 0; i < samples.length; i++) {
    const n = Math.max(-1, Math.min(1, samples[i]!));
    view.setInt16(44 + 2 * i, Math.round(n < 0 ? n * 32768 : n * 32767), true);
  }
  return result;
}

export function browserAudio(): VoiceIpc {
  let turn = 0;
  let recorder: MediaRecorder | undefined;
  let pendingStop = false;
  let bytes: ArrayBuffer | undefined;
  const close = () => {
    recorder?.stream.getTracks().forEach((track) => track.stop());
    recorder = undefined;
  };
  return {
    start: async (options, send) => {
      if (options.mode !== "audio" || !browserRecorderAvailable())
        throw new Error(`unavailable: ${translate("Recording requires HTTPS or localhost.")}`);
      const current = ++turn;
      pendingStop = false;
      const stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1 } });
      if (current !== turn || pendingStop) {
        stream.getTracks().forEach((track) => track.stop());
        send({ kind: "stopped" });
        return;
      }
      try {
        const active = new MediaRecorder(stream);
        recorder = active;
        const data: Blob[] = [];
        active.ondataavailable = (e) => {
          if (turn === current) data.push(e.data);
        };
        active.onerror = () => {
          if (current !== turn) return;
          ++turn;
          close();
          send({ kind: "error", code: "microphone-failed", message: translate("Recording interrupted.") });
        };
        active.onstop = async () => {
          if (current !== turn) return;
          close();
          let ctx: AudioContext | undefined;
          try {
            ctx = new AudioContext({ sampleRate: 16000 });
            const audio = await ctx.decodeAudioData(await new Blob(data).arrayBuffer());
            if (current !== turn) return;
            bytes = wave(audio.getChannelData(0), audio.sampleRate);
            send({ kind: "audio", name: recordingName(new Date()), seconds: Math.round(audio.duration) });
            send({ kind: "stopped" });
          } catch {
            if (current === turn)
              send({
                kind: "error",
                code: "microphone-failed",
                message: translate("Could not read the recorded audio."),
              });
          } finally {
            await ctx?.close().catch(() => {});
          }
        };
        active.start();
        send({ kind: "started", engine: "browser" });
      } catch (error) {
        stream.getTracks().forEach((track) => track.stop());
        recorder = undefined;
        throw error;
      }
    },
    stop: async () => {
      pendingStop = true;
      if (recorder?.state === "recording") recorder.stop();
    },
    cancel: async () => {
      turn++;
      bytes = undefined;
      close();
    },
    audio: async () => {
      const result = bytes;
      bytes = undefined;
      if (!result) throw new Error(translate("No recording."));
      return result;
    },
  };
}
