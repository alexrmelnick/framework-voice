// SPDX-License-Identifier: MIT
#include <glib-object.h>
// Small GTK 4 ABI surface so this can build with Fedora's runtime GTK package.
typedef struct _GtkWidget GtkWidget;
typedef struct _GtkWindow GtkWindow;
typedef struct _GtkLabel GtkLabel;
typedef struct _GtkBox GtkBox;
typedef struct _GtkEventController GtkEventController;
extern gboolean gtk_init_check(void);
extern GtkWidget *gtk_window_new(void);
extern void gtk_window_set_title(GtkWindow*, const char*);
extern void gtk_window_set_resizable(GtkWindow*, gboolean);
extern void gtk_window_set_child(GtkWindow*, GtkWidget*);
extern void gtk_window_present(GtkWindow*);
extern GtkWidget *gtk_box_new(int,int);
extern void gtk_box_append(GtkBox*,GtkWidget*);
extern GtkWidget *gtk_button_new_with_label(const char*);
extern GtkWidget *gtk_label_new(const char*);
extern void gtk_label_set_text(GtkLabel*,const char*);
extern void gtk_widget_set_margin_start(GtkWidget*,int);
extern void gtk_widget_set_margin_end(GtkWidget*,int);
extern void gtk_widget_set_margin_top(GtkWidget*,int);
extern void gtk_widget_set_margin_bottom(GtkWidget*,int);
extern void gtk_widget_add_css_class(GtkWidget*,const char*);
extern void gtk_widget_add_controller(GtkWidget*,GtkEventController*);
extern GtkEventController *gtk_event_controller_key_new(void);
extern void gtk_event_controller_set_propagation_phase(GtkEventController*,int);

extern void gtk_label_set_wrap(GtkLabel*,gboolean);
extern void gtk_label_set_wrap_mode(GtkLabel*,int);
extern void gtk_label_set_max_width_chars(GtkLabel*,int);
extern void gtk_widget_set_size_request(GtkWidget*,int,int);
static gboolean preview(GIOChannel *channel,GIOCondition condition,gpointer label){
    gchar *line=NULL;
    if(g_io_channel_read_line(channel,&line,NULL,NULL,NULL)!=G_IO_STATUS_NORMAL)
        return G_SOURCE_REMOVE;
    gtk_label_set_text(label,g_strchomp(line));
    g_free(line);
    return G_SOURCE_CONTINUE;
}
static GMainLoop *loop;
static gint64 start;
static int result=1;
static gboolean tick(gpointer label) {
    gint64 seconds=(g_get_monotonic_time()-start)/G_USEC_PER_SEC;
    char text[96];
    g_snprintf(text,sizeof text,"🎙  Listening    %02ld:%02ld",(long)(seconds/60),(long)(seconds%60));
    gtk_label_set_text(label,text);
    return G_SOURCE_CONTINUE;
}
static void finish(gpointer widget,gpointer choice) {
    result=GPOINTER_TO_INT(choice);
    g_main_loop_quit(loop);
}
static gboolean close_window(gpointer window,gpointer data) {
    finish(window,GINT_TO_POINTER(1));
    return TRUE;
}
static gboolean key(GtkEventController *controller,guint keyval,guint code,guint state,gpointer data){
    if(keyval==0xff1b) finish(NULL,GINT_TO_POINTER(1)); // Escape
    else if(keyval==0xff0d || keyval==0xff8d) finish(NULL,NULL); // Return or keypad Enter
    else return FALSE;
    return TRUE;
}
int main(void){
    if(!gtk_init_check()) return 2;
    loop=g_main_loop_new(NULL,FALSE);
    GtkWidget *window=gtk_window_new(), *box=gtk_box_new(1,14), *buttons=gtk_box_new(0,10);
    gtk_window_set_title((GtkWindow*)window,"Framework Voice");
    gtk_window_set_resizable((GtkWindow*)window,FALSE);
    gtk_window_set_child((GtkWindow*)window,box);
    gtk_widget_set_margin_start(box,22);
    gtk_widget_set_margin_end(box,22);
    gtk_widget_set_margin_top(box,18);
    gtk_widget_set_margin_bottom(box,18);
    GtkWidget *label=gtk_label_new(NULL);
    gtk_widget_add_css_class(label,"title-2");
    gtk_box_append((GtkBox*)box,label);
    GtkWidget *words=gtk_label_new("Live preview · Speak when ready");
    gtk_label_set_wrap((GtkLabel*)words,TRUE);
    gtk_label_set_wrap_mode((GtkLabel*)words,2);
    gtk_label_set_max_width_chars((GtkLabel*)words,48);
    gtk_widget_set_size_request(words,350,80);
    gtk_box_append((GtkBox*)box,words);
    GIOChannel *in=g_io_channel_unix_new(0);
    g_io_add_watch(in,G_IO_IN|G_IO_HUP,preview,words);
    gtk_box_append((GtkBox*)box,buttons);
    GtkWidget *cancel=gtk_button_new_with_label("Discard  ·  Esc");
    GtkWidget *done=gtk_button_new_with_label("Transcribe  ·  Enter");
    gtk_widget_add_css_class(done,"suggested-action");
    gtk_box_append((GtkBox*)buttons,cancel);
    gtk_box_append((GtkBox*)buttons,done);
    g_signal_connect(cancel,"clicked",G_CALLBACK(finish),GINT_TO_POINTER(1));
    g_signal_connect(done,"clicked",G_CALLBACK(finish),NULL);
    g_signal_connect(window,"close-request",G_CALLBACK(close_window),NULL);
    GtkEventController *keys=gtk_event_controller_key_new();
    gtk_event_controller_set_propagation_phase(keys,1); // GTK_PHASE_CAPTURE
    g_signal_connect(keys,"key-pressed",G_CALLBACK(key),NULL);
    gtk_widget_add_controller(window,keys);
    start=g_get_monotonic_time();
    tick(label);
    g_timeout_add(1000,tick,label);
    gtk_window_present((GtkWindow*)window);
    g_main_loop_run(loop);
    return result;
}
