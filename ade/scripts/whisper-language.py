#!/usr/bin/env python3
"""What automatic language detection costs and how often it is right, on a real whisper-server.

    ade/scripts/whisper-language.py <model.bin> <vad-model.bin> <new directory>

Speaks each sentence below with `say` (macOS, voices Zosia and Samantha) into the directory and sends it with the
arguments and the form ade uses (ade/tauri/src/speech/whisper.rs), once with `auto` and once with the language set.
pl1.wav and pl10.wav are the clips ADE_E2E_LANGUAGE takes in ade/web/e2e/voice.e2e.ts. Needs ffmpeg and whisper-server
in PATH; keep the directory's path short, a socket's may have about a hundred bytes."""

import json
import os
import socket
import statistics
import subprocess
import sys
import time
import wave

VOICES = {"pl": "Zosia", "en": "Samantha"}
NAMES = {"pl": "polish", "en": "english"}
SENTENCES = {
    "pl": [
        "Tak.",
        "Zapisz plik.",
        "Uruchom testy.",
        "Popraw błąd.",
        "Dodaj komentarz.",
        "Pokaż zmiany.",
        "Sprawdź testy w katalogu.",
        "Usuń ten plik proszę.",
        "Otwórz ustawienia projektu.",
        "Zmień nazwę funkcji.",
        "Uruchom wszystkie testy w katalogu projektu, potem popraw błędy w parserze i zapisz zmiany w nowej gałęzi "
        "razem z krótkim opisem.",
    ],
    "en": [
        "Yes.",
        "Save the file.",
        "Run the tests.",
        "Fix the bug.",
        "Add a comment.",
        "Show the changes.",
        "Check the tests in the folder.",
        "Please delete this file.",
        "Open the project settings now.",
        "Rename the function, please.",
        "Run all the tests in the project folder, then fix the errors in the parser and save the changes on a new "
        "branch with a short description.",
    ],
}
TIMED = (0, 6, 10)  # A short, a middling and a long sentence of each language.
ROUNDS = 12


def speak(directory: str) -> list[tuple[str, str, float, bytes]]:
    clips = []
    for language, sentences in SENTENCES.items():
        for number, sentence in enumerate(sentences):
            spoken, path = (os.path.join(directory, f"{language}{number}.{kind}") for kind in ("aiff", "wav"))
            subprocess.run(["say", "-v", VOICES[language], "-o", spoken, sentence], check=True)
            subprocess.run(["ffmpeg", "-loglevel", "error", "-i", spoken, "-ar", "16000", "-ac", "1", path], check=True)
            with wave.open(path) as clip:
                seconds = clip.getnframes() / clip.getframerate()
            with open(path, "rb") as file:
                clips.append((language, f"{language}{number}", seconds, file.read()))
    return clips


def ask(server: str, clip: bytes, language: str, reply: str = "text") -> tuple[float, str]:
    """The seconds a transcription took, and its answer."""
    boundary = "agent-voice-1"
    fields = {"language": language, "response_format": reply, "audio_ctx": max(512, min(1500, len(clip) // 640 + 250))}
    body = "".join(
        f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'
        for name, value in fields.items()
    ).encode()
    body += (
        f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="voice.wav"\r\n'
        "Content-Type: audio/wav\r\n\r\n"
    ).encode()
    body += clip + f"\r\n--{boundary}--\r\n".encode()
    head = (
        f"POST /inference HTTP/1.1\r\nHost: localhost\r\nContent-Type: multipart/form-data; boundary={boundary}\r\n"
        f"Content-Length: {len(body)}\r\nConnection: close\r\n\r\n"
    ).encode()
    with socket.socket(socket.AF_UNIX) as stream:
        stream.connect(server)
        started = time.perf_counter()
        stream.sendall(head + body)
        answer = b"".join(iter(lambda: stream.recv(65536), b""))
        took = time.perf_counter() - started
    status, _, text = answer.partition(b"\r\n\r\n")
    if b" 200 " not in status.splitlines()[0]:
        raise RuntimeError(answer.decode(errors="replace"))
    return took, " ".join(text.decode().split())


def wait_for(server: str, process: subprocess.Popen) -> None:
    for _ in range(6000):
        if process.poll() is not None:
            raise SystemExit(f"whisper-server exited with {process.returncode}")
        try:
            with socket.socket(socket.AF_UNIX) as stream:
                stream.connect(server)
            return
        except OSError:
            time.sleep(0.01)
    raise SystemExit("whisper-server did not start listening within a minute")


def main() -> None:
    model, vad, directory = sys.argv[1:]
    os.makedirs(directory)
    clips = speak(directory)
    server = os.path.join(directory, "w.sock")
    command = ["whisper-server", "-m", model, "--host", server, "-nt", "--vad", "-vm", vad]
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_for(server, process)
        ask(server, clips[0][3], "pl")  # The first request also warms the model up.
        right = dict.fromkeys(SENTENCES, 0)
        print("clip | seconds | detected | text with auto | text with the language set")
        for language, name, seconds, clip in clips:
            detected = json.loads(ask(server, clip, "auto", "verbose_json")[1])["detected_language"]
            right[language] += detected in (language, NAMES[language])
            print(name, f"{seconds:.2f}", detected, ask(server, clip, "auto")[1], ask(server, clip, language)[1], sep=" | ")
        for language, count in right.items():
            print(f"{language}: detected right {count} of {len(SENTENCES[language])}")
        print(f"\nclip | seconds | auto, ms | set, ms | difference, ms (medians of {ROUNDS}, taken in turns)")
        for language, name, seconds, clip in clips:
            if int(name.removeprefix(language)) not in TIMED:
                continue
            times: dict[str, list[float]] = {"auto": [], language: []}
            for number in range(ROUNDS):
                for asked in sorted(times, reverse=number % 2 == 0):
                    times[asked].append(ask(server, clip, asked)[0] * 1000)
            auto, fixed = (statistics.median(taken) for taken in times.values())
            print(name, f"{seconds:.2f}", f"{auto:.0f}", f"{fixed:.0f}", f"{auto - fixed:.0f}", sep=" | ")
    finally:
        process.kill()
        process.wait()


if __name__ == "__main__":
    main()
