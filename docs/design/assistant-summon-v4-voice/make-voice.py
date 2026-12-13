"""把 assistant-summon-v4.html 里的台词本，用 BreezeBlue 的语音接口配成录音。

先把密钥放进环境变量（要用存着克隆音色的那个账号的密钥；密钥不写进任何文件）：

    PowerShell：  $env:BREEZE_API_KEY = 'brz_...'

再运行。普通的 Python 就行，不需要装别的包；电脑上要有 ffmpeg：

    python make-voice.py            # 加 --dry-run 只看要配多少句，不调用接口

台词本里每个角色的 "speaker" 是 BreezeBlue 的音色编号（voc_ 开头），"voice" 是它显示的名字。
配过而且文字没变的句子会跳过，所以改了台词、或者给角色换了音色以后再跑一次，只补新的。
每配一句都要花积分。

产物：<音色编号>/<编号>.mp3，以及 clips.js（原型靠它知道哪句已经有录音）。
接口给回来的原始音频先放在 _raw 里，转完就删；中途断了再跑一次会接着用，不会重复花积分。
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.request
import wave
from array import array
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

HERE = Path(__file__).resolve().parent
API = "https://api.breeze.blue"
CLIPS_JS = "clips.js"
PREFIX = "window.VOICE_CLIPS = "
VOICE_ID = re.compile(r"^voc_[A-Za-z0-9_-]+$")
# The voices differ a lot in loudness as they come back. Each voice gets one gain, the same for
# all of its lines, so the voices match each other and a soft line stays softer than a loud one.
TARGET = 0.10   # the speech level a voice is brought to, about -20 dBFS
PEAK = 0.89     # no sample goes above this, about -1 dBFS


class Stop(Exception):
    """An answer no other line will get past either (the key is not accepted)."""


class Refused(Exception):
    """An answer a retry will not change for this line."""


def read_book(path):
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".json":
        return json.loads(text)
    found = re.search(r"/\*BOOK-START\*/(.*?)/\*BOOK-END\*/", text, re.S)
    if not found:
        sys.exit(f"没有在 {path.name} 里找到台词本（BOOK-START … BOOK-END）。")
    return json.loads(found.group(1))


def wanted(book, only):
    """Each (voice, text) of the book once, in book order, and the display name of each voice."""
    seen, out, names = set(), [], {}
    for key, who in book["characters"].items():
        if only and key not in only:
            continue
        voice = who["speaker"]
        if not VOICE_ID.match(voice):
            sys.exit(f"角色 {key} 的 speaker 不是 BreezeBlue 的音色编号（voc_ 开头）：{voice}")
        names.setdefault(voice, who.get("voice") or voice)
        for lines in who["lines"].values():
            for text in lines:
                if (voice, text) not in seen:
                    seen.add((voice, text))
                    out.append((voice, text))
    return out, names


def clip_key(voice, text):
    return voice + "|" + text


def clip_stem(voice, text):
    return voice + "/" + hashlib.sha1(clip_key(voice, text).encode("utf-8")).hexdigest()[:12]


def load_clips(out):
    path = out / CLIPS_JS
    if not path.exists():
        return {}
    text = path.read_text(encoding="utf-8").strip()
    return json.loads(text[len(PREFIX):].rstrip(";")) if text.startswith(PREFIX) else {}


def save_clips(out, clips):
    body = json.dumps(dict(sorted(clips.items())), ensure_ascii=False, indent=0)
    (out / CLIPS_JS).write_text(PREFIX + body + ";\n", encoding="utf-8")


def fetch(key, voice, text):
    """One line as WAV bytes. Waits and tries again when the service is busy."""
    url = f"{API}/v1/text-to-speech/{voice}?output_format=wav&delivery=sync"
    body = json.dumps({"text": text, "language_code": "zh", "voice_settings": {"speed": 1}}).encode("utf-8")
    pause, problem = 2.0, ""
    for attempt in range(5):
        if attempt:
            time.sleep(pause)
            pause = min(pause * 2, 60)
        request = urllib.request.Request(url, data=body, method="POST", headers={
            "xi-api-key": key, "Content-Type": "application/json", "User-Agent": "brimdeck-make-voice"})
        try:
            with urllib.request.urlopen(request, timeout=120) as answer:
                audio = answer.read()
            if audio[:4] == b"RIFF" and len(audio) > 44:
                return audio
            problem = "接口返回的不是 WAV 音频"
        except urllib.error.HTTPError as error:
            try:
                told = json.loads(error.read().decode("utf-8", "replace"))
                problem = f"{error.code} {told.get('code', '')}：{told.get('detail') or told.get('error') or ''}"
            except ValueError:
                problem = f"{error.code}"
            if error.code in (401, 403):
                raise Stop("BreezeBlue 没有接受这个密钥（" + problem + "）")
            if error.code in (400, 404, 422):
                raise Refused(problem)
            after = error.headers.get("Retry-After", "")
            if after.isdigit():
                pause = max(pause, min(int(after), 120))
        except OSError as error:      # no connection, timed out
            problem = f"没连上：{error}"
    raise Refused(problem + "（试了 5 次）")


def read_wav(path):
    """The samples of a 16-bit WAV as one channel, and its rate."""
    with wave.open(str(path), "rb") as source:
        if source.getsampwidth() != 2:
            raise ValueError("不是 16 位的 WAV")
        rate, channels = source.getframerate(), source.getnchannels()
        samples = array("h")
        samples.frombytes(source.readframes(source.getnframes()))
    if sys.byteorder == "big":
        samples.byteswap()
    if channels > 1:
        samples = array("h", (sum(samples[at:at + channels]) // channels for at in range(0, len(samples), channels)))
    return samples, rate


def measure(samples, rate):
    """Where the speech starts and ends (in samples) and how loud it is. None when there is no sound."""
    hop = max(1, rate // 100)
    levels = [(sum(x * x for x in samples[at:at + hop]) / hop) ** 0.5 for at in range(0, len(samples) - hop + 1, hop)]
    top = max(levels, default=0)
    if top < 30:
        return None
    loud = [index for index, level in enumerate(levels) if level > top * 0.01]
    # Kept on purpose: 60 ms before the first sound and 150 ms after the last, so a soft
    # consonant or the tail of a word is never cut. Only longer silence goes.
    start = max(0, loud[0] - 6) * hop
    end = min(len(samples), (loud[-1] + 16) * hop)
    voiced = [level for level in levels if level > top * 0.1]
    return start, end, (sum(level * level for level in voiced) / len(voiced)) ** 0.5 / 32768


def finish(samples, rate, start, end, gain):
    part = samples[start:end]
    peak = max(max(part), -min(part), 1)
    gain = min(gain, PEAK * 32767 / peak)
    scaled = [x * gain for x in part]
    fade = min(len(scaled) // 4, rate // 250)
    for index in range(fade):
        scaled[index] *= index / fade
        scaled[-1 - index] *= index / fade
    return array("h", (max(-32768, min(32767, round(x))) for x in scaled))


def write_mp3(samples, rate, target, ffmpeg):
    target.parent.mkdir(parents=True, exist_ok=True)
    if sys.byteorder == "big":
        samples = array("h", samples)
        samples.byteswap()
    done = subprocess.run([ffmpeg, "-y", "-loglevel", "error", "-f", "s16le", "-ar", str(rate), "-ac", "1", "-i", "-",
                           "-c:a", "libmp3lame", "-b:a", "96k", str(target)], input=samples.tobytes(), capture_output=True)
    if done.returncode:
        sys.exit("ffmpeg 转码失败：" + done.stderr.decode("utf-8", "replace").strip()[:300])


def main():
    parser = argparse.ArgumentParser(description="用 BreezeBlue 给台词本配音")
    parser.add_argument("--book", default=str(HERE.parent / "assistant-summon-v4.html"), help="带台词本的原型页面，或一个 .json")
    parser.add_argument("--out", default=str(HERE), help="录音放哪")
    parser.add_argument("--only", nargs="*", default=[], help="只配这几个角色（台词本里的英文键，如 sun da）")
    parser.add_argument("--jobs", type=int, default=3, help="同时向接口要几句")
    parser.add_argument("--limit", type=int, default=0, help="最多配几句（试一小批用）")
    parser.add_argument("--redo", action="store_true", help="已经配过的也重配")
    parser.add_argument("--redo-list", default="", help="一个文本文件，每行一条“音色编号|台词”，只重配这些")
    parser.add_argument("--dry-run", action="store_true", help="只看要配多少，不调用接口，不花积分")
    args = parser.parse_args()

    out = Path(args.out)
    clips = load_clips(out)
    again = set()
    if args.redo_list:
        again = {line.strip() for line in Path(args.redo_list).read_text(encoding="utf-8").splitlines() if line.strip()}
    lines, names = wanted(read_book(Path(args.book)), set(args.only))
    todo = [(voice, text) for voice, text in lines
            if args.redo or clip_key(voice, text) in again
            or clip_key(voice, text) not in clips or not (out / clips[clip_key(voice, text)]["f"]).exists()]
    if args.limit:
        todo = todo[:args.limit]
    if not todo:
        print("没有要配的句子。")
        return
    per_voice = {}
    for voice, text in todo:
        per_voice.setdefault(voice, []).append(text)
    print(f"要配 {len(todo)} 句，共 {sum(len(text) for _, text in todo)} 个字：" +
          " · ".join(f"{names[voice]} {len(texts)} 句" for voice, texts in per_voice.items()), flush=True)
    if args.dry_run:
        return

    key = os.environ.get("BREEZE_API_KEY", "").strip()
    if not key:
        sys.exit("先把 BreezeBlue 的密钥放进环境变量 BREEZE_API_KEY（PowerShell：$env:BREEZE_API_KEY = 'brz_...'）。")
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        sys.exit("找不到 ffmpeg，录音没法转成 mp3。")
    started = time.perf_counter()
    raw = out / "_raw"
    raw_of = lambda voice, text: raw / (clip_stem(voice, text) + ".wav")

    # 1. Ask the service for every line that has no audio waiting in _raw.
    missing = [(voice, text) for voice, text in todo if not raw_of(voice, text).exists()]
    failed, count = [], 0
    if missing:
        def get(voice, text):
            audio = fetch(key, voice, text)
            path = raw_of(voice, text)
            path.parent.mkdir(parents=True, exist_ok=True)
            part = path.with_suffix(".part")
            part.write_bytes(audio)
            part.replace(path)

        pool = ThreadPoolExecutor(max_workers=max(1, args.jobs))
        asked = {pool.submit(get, voice, text): (voice, text) for voice, text in missing}
        try:
            for future in as_completed(asked):
                voice, text = asked[future]
                count += 1
                try:
                    future.result()
                    print(f"  [{count:3}/{len(missing)}] {names[voice]} · {text}", flush=True)
                except Refused as problem:
                    failed.append((voice, text))
                    print(f"  [{count:3}/{len(missing)}] ! 没配成：{names[voice]} · {text} · {problem}", flush=True)
        except Stop as problem:
            pool.shutdown(wait=True, cancel_futures=True)
            sys.exit(f"{problem}。已经拿到的音频留在 _raw 里，换好密钥再跑一次会接着用。")
        pool.shutdown()

    # 2. Trim, level and encode. One gain per voice.
    made = 0
    for voice, texts in per_voice.items():
        ready = []
        for text in texts:
            path = raw_of(voice, text)
            if not path.exists():
                continue
            try:
                samples, rate = read_wav(path)
                found = measure(samples, rate)
            except (wave.Error, ValueError, EOFError) as problem:
                failed.append((voice, text))
                print(f"  ! 读不了这段音频：{names[voice]} · {text} · {problem}（原始音频留在 {path}）", flush=True)
                continue
            if not found:
                failed.append((voice, text))
                print(f"  ! 没有声音：{names[voice]} · {text}（原始音频留在 {path}）", flush=True)
                continue
            ready.append((text, path, samples, rate, found))
        if not ready:
            continue
        doing = {clip_key(voice, text) for text in texts}
        kept = [clip["g"] for name, clip in clips.items() if name.startswith(voice + "|") and name not in doing and "g" in clip]
        gain = kept[0] if kept else max(0.25, min(8.0, TARGET / statistics.median(found[2] for *_, found in ready)))
        print(f"  {names[voice]}：音量 ×{gain:.2f}" + ("（沿用这个音色以前的）" if kept else ""), flush=True)
        for text, path, samples, rate, (start, end, _) in ready:
            wave_out = finish(samples, rate, start, end, gain)
            name = clip_stem(voice, text) + ".mp3"
            write_mp3(wave_out, rate, out / name, ffmpeg)
            clips[clip_key(voice, text)] = {"f": name, "s": round(len(wave_out) / rate, 2), "g": round(gain, 3)}
            path.unlink()
            made += 1
        save_clips(out, clips)
    if raw.exists() and not any(path.is_file() for path in raw.rglob("*")):
        shutil.rmtree(raw)
    print(f"配好 {made} 句" + (f"，{len(failed)} 句没配成" if failed else "") + f"，共用 {time.perf_counter() - started:.0f} 秒。", flush=True)
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
