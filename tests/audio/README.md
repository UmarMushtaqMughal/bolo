# Test recording

`roman-urdu.flac` is one spoken question, "پاکستان کو آزادی کب ملی؟" ("When did Pakistan become
independent?"). The smoke tests use it as the voice of the user.

It comes from [Simple Voice Questions (SVQ)](https://huggingface.co/datasets/google/svq) by Google,
locale `ur_pk`, in the 16 kHz copy published as
[meetkai/urdu-asr-eval](https://huggingface.co/datasets/meetkai/urdu-asr-eval). Both share the audio
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The recording was not changed.

> Heigold, Variani, Bagby, Allauzen, Ma, Kumar, Riley: *Massive Sound Embedding Benchmark (MSEB)*,
> NeurIPS 2025 Datasets and Benchmarks Track.

To test with your own voice: `bolo-cli smoke speech dictation --audio my-recording.wav`
