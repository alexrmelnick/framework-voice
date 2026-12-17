// SPDX-License-Identifier: MIT
#include <gio/gio.h>
#include <stdio.h>
#include <string.h>
static char *request(GDBusConnection *bus,const char *method,GVariant *args){
    GVariant *response=g_dbus_connection_call_sync(bus,"org.gnome.Shell",
        "/local/FrameworkVoice/Input","local.FrameworkVoice.Input",method,args,
        G_VARIANT_TYPE("(s)"),G_DBUS_CALL_FLAGS_NO_AUTO_START,1000,NULL,NULL);
    if(!response) return g_strdup("offline");
    char *status=NULL;
    g_variant_get(response,"(s)",&status);
    g_variant_unref(response);
    return status;
}
int main(void){
    GDBusConnection *bus=g_bus_get_sync(G_BUS_TYPE_SESSION,NULL,NULL);
    if(!bus) return 1;
    gchar *state=request(bus,"Begin",NULL);
    puts(state);
    fflush(stdout);
    if(strcmp(state,"ready")) return 1;
    g_free(state);
    GString *text=g_string_new(NULL);
    char chunk[4096];
    size_t n;
    while((n=fread(chunk,1,sizeof(chunk),stdin))){
        if(text->len+n>1000000) return 1;
        g_string_append_len(text,chunk,n);
    }
    if(ferror(stdin) || !text->len || !g_utf8_validate(text->str,text->len,NULL)) return 1;
    // Keep each Wayland text-input message small and split only between codepoints.
    const char *p=text->str;
    const char *end=p+text->len;
    while(p<end){
        const char *next=end-p>3800?p+3800:end;
        while(next>p && next<end && ((*next & 0xc0)==0x80)) --next;
        if(next==p) return 1;
        gchar *part=g_strndup(p,next-p);
        gboolean ok=FALSE;
        for(int i=0;i<16;i++){
            state=request(bus,"Finish",g_variant_new("(sb)",part,next==end));
            ok=!strcmp(state,"committed");
            gboolean retry=!strcmp(state,"waiting");
            g_free(state);
            if(!retry) break;
            g_usleep(40000);
        }
        g_free(part);
        if(!ok) {
            g_printerr("Framework Voice: direct input not confirmed. Check original focus.\n");
            return 1;
        }
        p=next;
    }
    return 0;
}
