"""Tries Fido's day-summary prompts on real brains (a made-up day), printing what each writes."""
import json, subprocess, sys, time, urllib.request

def ask(port, msgs, tokens, faithful):
    body = {"messages": msgs, "max_tokens": tokens, "stream": False}
    if faithful:
        body.update(temperature=0.1, top_p=0.9, repeat_penalty=1.0, presence_penalty=0.0, frequency_penalty=0.0)
    else:
        body.update(temperature=0.6, repeat_penalty=1.12, presence_penalty=0.4, frequency_penalty=0.3)
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(req, timeout=900))["choices"][0]["message"]["content"]

def prompt(*args):
    return json.loads(subprocess.check_output(["./dayprompt", *args]))

server, model, name = sys.argv[1], sys.argv[2], sys.argv[3]
p = subprocess.Popen([server, "-m", model, "--port", "8090", "-c", "8192", "-np", "1"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
for _ in range(120):
    try:
        urllib.request.urlopen("http://127.0.0.1:8090/health", timeout=2); break
    except Exception:
        time.sleep(2)
for faithful in ([True, False] if name == "Quicker" else [True]):
    notes = ask(8090, [{"role": m["role"], "content": m["content"]} for m in prompt()], 500, faithful)
    open("notes.txt", "w").write(notes)
    summary = ask(8090, prompt("summary", "notes.txt"), 400, faithful)
    print(f"===== {name}, {'steady settings' if faithful else 'old chat settings'} =====\n--- facts:\n{notes}\n--- summary:\n{summary}\n", flush=True)
p.terminate()
