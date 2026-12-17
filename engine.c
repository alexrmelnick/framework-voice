// SPDX-License-Identifier: MIT
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sherpa-onnx/c-api/c-api.h>
#define AF_MODEL "kokoro-en-v0_19/"
#define KOKORO "kokoro-multi-lang-v1_0/"
#define VOICE "vits-piper-en_US-lessac-medium/"
static void send_frame(const void *data, uint32_t size) {
    if (!fwrite(&size,4,1,stdout) || fwrite(data,1,size,stdout)!=size || fflush(stdout)) exit(1);
}
int main(void) {
    SherpaOnnxOfflineRecognizerConfig a={0};
    a.feat_config.sample_rate=16000;
    a.feat_config.feature_dim=80;
    a.model_config.whisper.encoder="base.en-encoder.int8.onnx";
    a.model_config.whisper.decoder="base.en-decoder.int8.onnx";
    a.model_config.whisper.language="en";
    a.model_config.whisper.task="transcribe";
    a.model_config.tokens="base.en-tokens.txt";
    a.model_config.model_type="whisper";
    a.model_config.provider="cpu";
    a.model_config.num_threads=6;
    a.decoding_method="greedy_search";
    const SherpaOnnxOfflineRecognizer *asr=SherpaOnnxCreateOfflineRecognizer(&a);
    SherpaOnnxOfflineTtsConfig t={0};
    int speaker=-1, af=0;
    FILE *choice=fopen("kokoro.sid","r");
    if (choice) {
        if (fscanf(choice,"%d",&speaker)!=1 || speaker<0 || speaker>27) return 1;
        char version[16]={0};
        if (fscanf(choice,"%15s",version)==1) {
            if (strcmp(version,"af") || speaker!=0) return 1;
            af=1;
        }
        fclose(choice);
        t.model.kokoro.model=af ? AF_MODEL "model.onnx" : KOKORO "model.onnx";
        t.model.kokoro.voices=af ? AF_MODEL "voices.bin" : KOKORO "voices.bin";
        t.model.kokoro.tokens=af ? AF_MODEL "tokens.txt" : KOKORO "tokens.txt";
        t.model.kokoro.data_dir=af ? AF_MODEL "espeak-ng-data" : KOKORO "espeak-ng-data";
        if (!af) t.model.kokoro.lexicon=KOKORO "lexicon-us-en.txt," KOKORO "lexicon-zh.txt";
        t.model.kokoro.length_scale=1.0f;
    } else {
        t.model.vits.model=VOICE "en_US-lessac-medium.onnx";
        t.model.vits.tokens=VOICE "tokens.txt";
        t.model.vits.data_dir=VOICE "espeak-ng-data";
    }
    t.model.num_threads=af?8:3;
    t.model.provider="cpu";
    t.max_num_sentences=1;
    const SherpaOnnxOfflineTts *tts=SherpaOnnxCreateOfflineTts(&t);
    if (!asr || !tts) return 1;
    int rate=SherpaOnnxOfflineTtsSampleRate(tts);
    if (rate!=24000 && rate!=22050) return 1;
    if (speaker>=SherpaOnnxOfflineTtsNumSpeakers(tts)) return 1;
    send_frame(rate==24000?"24000":"22050",5);
    int op;
    while ((op=getchar())!=EOF) {
        uint32_t len;
        if (!fread(&len,4,1,stdin) || len>2000000) return 1;
        void *buf=calloc(len+1,1);
        if (!buf || fread(buf,1,len,stdin)!=len) return 1;
        if (op=='r' || (op>=128 && op<156 && !af && speaker>=0)) {
            SherpaOnnxGenerationConfig config={0};
            config.sid=op>=128?op-128:(speaker>=0?speaker:0);
            config.speed=speaker>=0 && !af?0.98f:1.0f;
            config.silence_scale=0.2f;
            const SherpaOnnxGeneratedAudio *audio=SherpaOnnxOfflineTtsGenerateWithConfig(tts,buf,&config,NULL,NULL);
            if (!audio || audio->sample_rate!=rate || audio->n<=0 || audio->n>8000000) return 1;
            int16_t *out=calloc(audio->n,sizeof(*out));
            if (!out) return 1;
            for (int i=0;i<audio->n;i++) {
                float x=audio->samples[i];
                out[i]=x>=1?32767:x<=-1?-32768:x==x?(int16_t)(x*32767):0;
            }
            send_frame(out,2*audio->n);
            free(out);
            SherpaOnnxDestroyOfflineTtsGeneratedAudio(audio);
        } else {
            const SherpaOnnxOfflineStream *stream=SherpaOnnxCreateOfflineStream(asr);
            float *samples=calloc(len/2,sizeof(float));
            if (!stream || !samples) return 1;
            for (uint32_t i=0;i<len/2;i++) samples[i]=((int16_t*)buf)[i]/32768.f;
            SherpaOnnxAcceptWaveformOffline(stream,op=='t'?rate:16000,samples,len/2);
            SherpaOnnxDecodeOfflineStream(asr,stream);
            const SherpaOnnxOfflineRecognizerResult *res=SherpaOnnxGetOfflineStreamResult(stream);
            if (!res || !res->text) return 1;
            send_frame(res->text,strlen(res->text));
            SherpaOnnxDestroyOfflineRecognizerResult(res);
            SherpaOnnxDestroyOfflineStream(stream);
            free(samples);
        }
        free(buf);
    }
    SherpaOnnxDestroyOfflineRecognizer(asr);
    SherpaOnnxDestroyOfflineTts(tts);
}
