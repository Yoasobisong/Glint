import os, sys, time
ROOT = r'D:\PRJ\deepseek-voice'
sys.path.insert(0, ROOT + r'\third_party\CosyVoice'); sys.path.insert(0, ROOT + r'\third_party\CosyVoice\third_party\Matcha-TTS')
os.environ.setdefault('HF_HUB_OFFLINE', '1'); os.environ.setdefault('TRANSFORMERS_OFFLINE', '1')
import torch, torchaudio
t = time.time()
from cosyvoice.cli.cosyvoice import AutoModel
cv = AutoModel(model_dir=ROOT + r'\models\Fun-CosyVoice3-0.5B-2512')
print('LOAD %.1fs sr=%d cuda=%s type=%s' % (time.time() - t, cv.sample_rate, torch.cuda.is_available(), type(cv).__name__), flush=True)
prompt = ROOT + r'\third_party\CosyVoice\asset\zero_shot_prompt.wav'
PT = 'You are a helpful assistant.<|endofprompt|>希望你以后能够做的比我还好呦。'
I = lambda s: 'You are a helpful assistant. ' + s + '<|endofprompt|>'
tests = [
 ('zs-1', None, '哟，居然一次过。'),
 ('zs-2', None, '第三次了，要不咱换个思路？'),
 ('zs-3', None, '干嘛？'),
 ('happy', I('请非常开心地说一句话。'), '做完啦！太顺了吧！'),
 ('angry', I('请非常生气地说一句话。'), '别戳了！干活去！'),
 ('sad', I('请非常伤心地说一句话。'), '完了，又挂了。'),
 ('soft', I('Please say a sentence in a very soft voice.'), '一点了，还不睡。'),
 ('fast', I('请用尽可能快地语速说一句话。'), '到点了，别装没听见。'),
 ('dongbei', I('请用东北话表达。'), '俩小时没动了，屁股不麻吗？'),
 ('sichuan', I('请用四川话表达。'), '莫慌，歇五分钟再看。'),
 ('tianjin', I('请用天津话表达。'), '又是这首？第五遍了。'),
]
torch.cuda.reset_peak_memory_stats()
for name, ins, text in tests:
    t = time.time(); chunks = []
    try:
        gen = cv.inference_zero_shot(text, PT, prompt, stream=False) if ins is None else cv.inference_instruct2(text, ins, prompt, stream=False)
        for j in gen: chunks.append(j['tts_speech'])
        wav = torch.cat(chunks, dim=1); took = time.time() - t; secs = wav.shape[1] / cv.sample_rate
        torchaudio.save(name + '.wav', wav.cpu(), cv.sample_rate)
        print('OK %-8s gen %.2fs audio %.2fs rtf %.2f | %s' % (name, took, secs, took / max(secs, .01), text), flush=True)
    except Exception as e:
        import traceback; traceback.print_exc(); print('FAIL', name, repr(e)[:200], flush=True)
print('GPU peak MB', round(torch.cuda.max_memory_allocated() / 1024 ** 2), flush=True)
