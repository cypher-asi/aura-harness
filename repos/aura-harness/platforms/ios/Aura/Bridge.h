#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
void *aura_create(void *layer, const char *origin, bool preview);
void aura_suspend(void *handle);
void aura_destroy(void *);
int32_t aura_draw(void *,uint32_t,uint32_t,float,bool);
void aura_activate(void *,size_t);
void aura_edit(void *,size_t,const char *);
void aura_scroll(void *,float);
char *aura_controls(void *);
void aura_free_string(char *);

void aura_attach(void *,const char *,const char *,const uint8_t *,size_t);
