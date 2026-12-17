// SPDX-License-Identifier: MIT
#include <atspi/atspi.h>
#include <stdio.h>
#include <string.h>
static gint64 deadline;
static int remaining=1800;
static int has(AtspiAccessible *a, AtspiStateType bit) {
    AtspiStateSet *s=atspi_accessible_get_state_set(a);
    if (!s) return 0;
    int result=atspi_state_set_contains(s,bit);
    g_object_unref(s);
    return result;
}
static void find(AtspiAccessible *a,int depth,const char *expected) {
    if (!a || depth>80 || --remaining<0 || g_get_monotonic_time()>deadline) return;
    if (depth==2 && !has(a,ATSPI_STATE_ACTIVE)) return;
    // Ask the active window for its focused descendant before walking a large
    // document. Browsers may expose a text field after thousands of siblings.
    if (depth==2) {
        AtspiCollection *collection=atspi_accessible_get_collection_iface(a);
        if (collection) {
            AtspiStateSet *states=atspi_state_set_new(NULL);
            atspi_state_set_add(states,ATSPI_STATE_FOCUSED);
            AtspiMatchRule *rule=atspi_match_rule_new(states,ATSPI_Collection_MATCH_ALL,
                NULL,ATSPI_Collection_MATCH_ALL,NULL,ATSPI_Collection_MATCH_ALL,
                NULL,ATSPI_Collection_MATCH_ALL,FALSE);
            GArray *matches=atspi_collection_get_matches(collection,rule,
                ATSPI_Collection_SORT_ORDER_CANONICAL,8,TRUE,NULL);
            if (matches) {
                for (guint i=0; i<matches->len; ++i)
                    find(g_array_index(matches,AtspiAccessible*,i),80,expected);
                g_array_unref(matches);
            }
            g_object_unref(rule);
            g_object_unref(states);
            g_object_unref(collection);
        }
    }
    if (depth>=2 && has(a,ATSPI_STATE_FOCUSED)) {
        if (atspi_accessible_get_role(a,NULL)==ATSPI_ROLE_PASSWORD_TEXT) exit(2);
        if (has(a,ATSPI_STATE_EDITABLE)) {
            AtspiText *text=atspi_accessible_get_text_iface(a);
            AtspiEditableText *edit=atspi_accessible_get_editable_text_iface(a);
            if (!text || !edit || atspi_text_get_n_selections(text,NULL)!=0) exit(1);
            int pos=atspi_text_get_caret_offset(text,NULL);
            if (pos<0) exit(1);
            char *token=g_strdup_printf("%u:%s:%d",atspi_accessible_get_process_id(a,NULL),((AtspiObject *)a)->path,pos);
            if (!expected) {fputs(token,stdout);exit(0);}
            if (strcmp(expected,token)) exit(1);
            char data[65537];
            size_t n=fread(data,1,sizeof(data)-1,stdin);
            data[n]=0;
            if (!n || n>=sizeof(data)-1 || !g_utf8_validate(data,n,NULL) || !has(a,ATSPI_STATE_FOCUSED)) exit(1);
            exit(atspi_editable_text_insert_text(edit,pos,data,n,NULL)?0:1);
        }
    }
    if (depth==80 || (depth>2 && !has(a,ATSPI_STATE_SHOWING))) return;
    int count=atspi_accessible_get_child_count(a,NULL);
    for(int i=0;i<count && remaining>0 && g_get_monotonic_time()<deadline;i++){
        AtspiAccessible *child=atspi_accessible_get_child_at_index(a,i,NULL);
        if(child){find(child,depth+1,expected);g_object_unref(child);}
    }
}
int main(int argc,char **argv){
    atspi_set_timeout(60,100);
    if(atspi_init()!=0) return 1;
    deadline=g_get_monotonic_time()+240000;
    find(atspi_get_desktop(0),0,argc>1?argv[1]:NULL);
    return 1;
}
