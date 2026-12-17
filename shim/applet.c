#include <cairo-dock.h>
#include <math.h>
#include <stdint.h>
#include <stddef.h>

typedef struct SpectrumEngine SpectrumEngine;
extern SpectrumEngine *spectrum_engine_new(int num_bars, double sensitivity);
extern void spectrum_engine_update_config(SpectrumEngine *eng, int num_bars, double sensitivity);
extern int spectrum_engine_num_color_styles(void);
extern int spectrum_engine_hit_test(int width, int height, double norm_x);
extern void spectrum_engine_sample_gradient(int color_style, const double *custom_colors, double *out_rgb_15);
extern void spectrum_engine_draw_preview(cairo_t *cr, int width, int height, int num_bars,
                                         int color_style, const double *custom_colors,
                                         int show_buttons, int is_playing, double phase,
                                         double hover_alpha, const double *btn_hover);
extern void spectrum_engine_draw(SpectrumEngine *eng, cairo_t *cr, int width, int height,
                                 int color_style, const double *custom_colors,
                                 int show_buttons, double hover_norm_x);
extern int spectrum_engine_poll_title(SpectrumEngine *eng, uint64_t *last_version, char *buf, size_t buf_len);
extern void spectrum_engine_free(SpectrumEngine *eng);

typedef struct _AppletConfig {
    gint iColorStyle;
    gdouble fCustomColors[9];
    gboolean bShowButtons;
    gint iNumBars;
    gdouble fSensitivity;
} AppletConfig;

typedef struct _AppletData {
    SpectrumEngine *pEngine;
    guint iTimerId;
    uint64_t uTitleVersion;
} AppletData;

CD_APPLET_H

static double _get_pointer_norm_x(gboolean bRequireInside) {
    if (!myIcon || !myContainer) return -1.0;

    if (myDock) {
        if (bRequireInside && !myDock->container.bInside) return -1.0;
        double icon_w = myIcon->fWidth * myIcon->fScale;
        if (icon_w <= 1.0) return -1.0;
        double rel_x = (double)myDock->container.iMouseX - myIcon->fDrawX;
        if (bRequireInside) {
            if (myDock->container.bIsHorizontal) {
                if (!myIcon->bPointed && (rel_x < 0.0 || rel_x > icon_w)) return -1.0;
            } else {
                if (!myIcon->bPointed) return -1.0;
            }
        }
        if (rel_x < 0.0 || rel_x > icon_w) {
            if (!bRequireInside || !myIcon->bPointed) return -1.0;
            rel_x = rel_x < 0.0 ? 0.0 : icon_w;
        }
        return rel_x / icon_w;
    }

    if (myDesklet) {
        if (bRequireInside && !myDesklet->container.bInside) return -1.0;
        double w = (double)myDesklet->container.iWidth;
        if (w <= 1.0) return -1.0;
        double rel_x = (double)myDesklet->container.iMouseX;
        if (rel_x < 0.0 || rel_x > w) return -1.0;
        return rel_x / w;
    }

    return -1.0;
}

static void _cycle_color_style(void) {
    int count = spectrum_engine_num_color_styles();
    if (count <= 0) count = 1;
    myConfig.iColorStyle = (myConfig.iColorStyle + 1) % count;
    if (CD_APPLET_MY_CONF_FILE != NULL) {
        cairo_dock_update_conf_file(CD_APPLET_MY_CONF_FILE,
            G_TYPE_INT, "Configuration", "color style", myConfig.iColorStyle,
            G_TYPE_INVALID);
    }
}

/* ---------- Live Settings Preview Widget (Spectrum -> Configure) ---------- */

typedef struct _PreviewState {
    GtkWidget *pStyleCombo;
    GtkWidget *pColorBtn[3];
    GtkWidget *pShowButtonsCheck;
    GtkWidget *pNumBarsSpin;
    GtkWidget *pIconWidthSpin;
    GtkWidget *pIconHeightSpin;

    GtkWidget *pSpecArea;
    GtkWidget *pSizeLabel;
    GtkWidget *pGradArea;
    GtkWidget *pSwatchArea[5];
    GtkWidget *pHexLabel[5];

    gint iColorStyle;
    gdouble fCustomColors[9];
    gboolean bShowButtons;
    gint iNumBars;
    gint iIconWidth;
    gint iIconHeight;
    gdouble fSampledRgb[15];

    gdouble fPhase;
    gdouble fHoverNormX;
    gdouble fHoverAlpha;
    gdouble fBtnHover[3];
    gboolean bIsPlaying;
    guint iTimerId;
} PreviewState;

static void _rounded_rect_path(cairo_t *cr, double x, double y, double w, double h, double r) {
    if (r > w * 0.5) r = w * 0.5;
    if (r > h * 0.5) r = h * 0.5;
    if (r < 0.0) r = 0.0;
    cairo_new_path(cr);
    cairo_arc(cr, x + w - r, y + r, r, -G_PI_2, 0.0);
    cairo_arc(cr, x + w - r, y + h - r, r, 0.0, G_PI_2);
    cairo_arc(cr, x + r, y + h - r, r, G_PI_2, G_PI);
    cairo_arc(cr, x + r, y + r, r, G_PI, 1.5 * G_PI);
    cairo_close_path(cr);
}

static void _preview_sync_from_widgets(PreviewState *st) {
    if (st->pStyleCombo && GTK_IS_COMBO_BOX(st->pStyleCombo)) {
        gint active = gtk_combo_box_get_active(GTK_COMBO_BOX(st->pStyleCombo));
        if (active >= 0) st->iColorStyle = active;
    }
    for (int i = 0; i < 3; i++) {
        if (st->pColorBtn[i] && GTK_IS_COLOR_CHOOSER(st->pColorBtn[i])) {
            GdkRGBA rgba;
            gtk_color_chooser_get_rgba(GTK_COLOR_CHOOSER(st->pColorBtn[i]), &rgba);
            st->fCustomColors[i * 3 + 0] = rgba.red;
            st->fCustomColors[i * 3 + 1] = rgba.green;
            st->fCustomColors[i * 3 + 2] = rgba.blue;
        }
    }
    if (st->pShowButtonsCheck && GTK_IS_TOGGLE_BUTTON(st->pShowButtonsCheck)) {
        st->bShowButtons = gtk_toggle_button_get_active(GTK_TOGGLE_BUTTON(st->pShowButtonsCheck));
    }
    if (st->pNumBarsSpin && GTK_IS_SPIN_BUTTON(st->pNumBarsSpin)) {
        st->iNumBars = gtk_spin_button_get_value_as_int(GTK_SPIN_BUTTON(st->pNumBarsSpin));
    }

    int cur_w = 0, cur_h = 0;
    if (myIcon && myContainer) {
        CD_APPLET_GET_MY_ICON_EXTENT(&cur_w, &cur_h);
    }
    int iw = (st->pIconWidthSpin && GTK_IS_SPIN_BUTTON(st->pIconWidthSpin))
        ? gtk_spin_button_get_value_as_int(GTK_SPIN_BUTTON(st->pIconWidthSpin)) : 0;
    int ih = (st->pIconHeightSpin && GTK_IS_SPIN_BUTTON(st->pIconHeightSpin))
        ? gtk_spin_button_get_value_as_int(GTK_SPIN_BUTTON(st->pIconHeightSpin)) : 0;
    st->iIconWidth  = iw > 0 ? iw : (cur_w > 0 ? cur_w : 48);
    st->iIconHeight = ih > 0 ? ih : (cur_h > 0 ? cur_h : 48);

    if (st->pSizeLabel) {
        char size_markup[160];
        if (iw == 0 && ih == 0) {
            g_snprintf(size_markup, sizeof(size_markup),
                "<span size='small' alpha='75%%'>Icon size: <b>%d \303\227 %d px</b> (dock default — change in the <b>Icon</b> tab)</span>",
                st->iIconWidth, st->iIconHeight);
        } else {
            g_snprintf(size_markup, sizeof(size_markup),
                "<span size='small' alpha='75%%'>Icon size: <b>%d \303\227 %d px</b> (change in the <b>Icon</b> tab)</span>",
                st->iIconWidth, st->iIconHeight);
        }
        gtk_label_set_markup(GTK_LABEL(st->pSizeLabel), size_markup);
    }

    spectrum_engine_sample_gradient(st->iColorStyle, st->fCustomColors, st->fSampledRgb);

    for (int i = 0; i < 5; i++) {
        int r = (int)lround(CLAMP(st->fSampledRgb[i * 3 + 0], 0.0, 1.0) * 255.0);
        int g = (int)lround(CLAMP(st->fSampledRgb[i * 3 + 1], 0.0, 1.0) * 255.0);
        int b = (int)lround(CLAMP(st->fSampledRgb[i * 3 + 2], 0.0, 1.0) * 255.0);
        char markup[64];
        g_snprintf(markup, sizeof(markup), "<span font_family='monospace' size='small'>#%02x%02x%02x</span>", r, g, b);
        if (st->pHexLabel[i]) gtk_label_set_markup(GTK_LABEL(st->pHexLabel[i]), markup);
        if (st->pSwatchArea[i]) gtk_widget_queue_draw(st->pSwatchArea[i]);
    }
    if (st->pGradArea) gtk_widget_queue_draw(st->pGradArea);
    if (st->pSpecArea) gtk_widget_queue_draw(st->pSpecArea);
}

static void _on_config_widget_changed(G_GNUC_UNUSED GtkWidget *w, gpointer data) {
    _preview_sync_from_widgets((PreviewState *)data);
}

static void _preview_spec_box(GtkWidget *area, const PreviewState *st,
                              double *out_x, double *out_y, double *out_w, double *out_h) {
    int aw = gtk_widget_get_allocated_width(area);
    int ah = gtk_widget_get_allocated_height(area);
    double max_w = (double)aw - 16.0;
    if (max_w < 32.0) max_w = (double)aw;
    double max_h = (double)ah - 10.0;
    if (max_h < 20.0) max_h = (double)ah;

    double iw = (double)(st->iIconWidth > 4 ? st->iIconWidth : 48);
    double ih = (double)(st->iIconHeight > 4 ? st->iIconHeight : 48);

    double scale = max_h / ih;
    if (iw * scale > max_w) scale = max_w / iw;
    double sw = iw * scale;
    double sh = ih * scale;

    *out_x = ((double)aw - sw) * 0.5;
    *out_y = ((double)ah - sh) * 0.5;
    *out_w = sw;
    *out_h = sh;
}

static gboolean _on_preview_spec_draw(GtkWidget *area, cairo_t *cr, gpointer data) {
    PreviewState *st = (PreviewState *)data;
    int aw = gtk_widget_get_allocated_width(area);
    int ah = gtk_widget_get_allocated_height(area);
    if (aw <= 4 || ah <= 4) return FALSE;

    // Dark rounded top-bar glass backdrop
    _rounded_rect_path(cr, 0.5, 0.5, (double)aw - 1.0, (double)ah - 1.0, 8.0);
    cairo_set_source_rgba(cr, 0.04, 0.05, 0.08, 0.96);
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.12);
    cairo_stroke(cr);

    double sx, sy, sw, sh;
    _preview_spec_box(area, st, &sx, &sy, &sw, &sh);

    // Subtle dashed/hairline frame showing the exact icon-size footprint
    _rounded_rect_path(cr, sx - 0.5, sy - 0.5, sw + 1.0, sh + 1.0, 4.0);
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.08);
    cairo_stroke(cr);

    int iw = st->iIconWidth > 4 ? st->iIconWidth : 48;
    int ih = st->iIconHeight > 4 ? st->iIconHeight : 48;

    cairo_save(cr);
    cairo_rectangle(cr, sx, sy, sw, sh);
    cairo_clip(cr);
    cairo_translate(cr, sx, sy);
    cairo_scale(cr, sw / (double)iw, sh / (double)ih);
    cairo_push_group(cr);
    spectrum_engine_draw_preview(cr, iw, ih, st->iNumBars,
                                 st->iColorStyle, st->fCustomColors,
                                 st->bShowButtons ? 1 : 0, st->bIsPlaying ? 1 : 0,
                                 st->fPhase, st->fHoverAlpha, st->fBtnHover);
    cairo_pop_group_to_source(cr);
    cairo_paint(cr);
    cairo_restore(cr);

    return FALSE;
}

static gboolean _on_preview_grad_draw(GtkWidget *area, cairo_t *cr, gpointer data) {
    PreviewState *st = (PreviewState *)data;
    int aw = gtk_widget_get_allocated_width(area);
    int ah = gtk_widget_get_allocated_height(area);
    if (aw <= 4 || ah <= 2) return FALSE;

    cairo_pattern_t *pat = cairo_pattern_create_linear(0.0, 0.0, (double)aw, 0.0);
    static const double fracs[5] = {0.0, 0.25, 0.5, 0.75, 1.0};
    for (int i = 0; i < 5; i++) {
        cairo_pattern_add_color_stop_rgb(pat, fracs[i],
            st->fSampledRgb[i * 3 + 0],
            st->fSampledRgb[i * 3 + 1],
            st->fSampledRgb[i * 3 + 2]);
    }
    _rounded_rect_path(cr, 0.5, 0.5, (double)aw - 1.0, (double)ah - 1.0, (double)ah * 0.5);
    cairo_set_source(cr, pat);
    cairo_fill_preserve(cr);
    cairo_pattern_destroy(pat);

    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.14);
    cairo_stroke(cr);
    return FALSE;
}

static gboolean _on_preview_swatch_draw(GtkWidget *area, cairo_t *cr, gpointer data) {
    PreviewState *st = (PreviewState *)data;
    int idx = GPOINTER_TO_INT(g_object_get_data(G_OBJECT(area), "swatch-idx"));
    if (idx < 0 || idx >= 5) return FALSE;
    int aw = gtk_widget_get_allocated_width(area);
    int ah = gtk_widget_get_allocated_height(area);

    _rounded_rect_path(cr, 0.5, 0.5, (double)aw - 1.0, (double)ah - 1.0, 3.0);
    cairo_set_source_rgb(cr,
        st->fSampledRgb[idx * 3 + 0],
        st->fSampledRgb[idx * 3 + 1],
        st->fSampledRgb[idx * 3 + 2]);
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.0);
    cairo_set_source_rgba(cr, 1.0, 1.0, 1.0, 0.22);
    cairo_stroke(cr);
    return FALSE;
}

static gboolean _on_preview_motion(GtkWidget *area, GdkEventMotion *ev, gpointer data) {
    PreviewState *st = (PreviewState *)data;
    double sx, sy, sw, sh;
    _preview_spec_box(area, st, &sx, &sy, &sw, &sh);
    if (sw > 1.0 && ev->x >= sx && ev->x <= sx + sw) {
        st->fHoverNormX = (ev->x - sx) / sw;
    } else {
        st->fHoverNormX = -1.0;
    }
    return FALSE;
}

static gboolean _on_preview_leave(G_GNUC_UNUSED GtkWidget *area, G_GNUC_UNUSED GdkEventCrossing *ev, gpointer data) {
    PreviewState *st = (PreviewState *)data;
    st->fHoverNormX = -1.0;
    return FALSE;
}

static gboolean _on_preview_button_press(GtkWidget *area, GdkEventButton *ev, gpointer data) {
    if (ev->button != 1) return FALSE;
    PreviewState *st = (PreviewState *)data;
    double sx, sy, sw, sh;
    _preview_spec_box(area, st, &sx, &sy, &sw, &sh);
    if (sw <= 1.0 || ev->x < sx || ev->x > sx + sw) return FALSE;

    int iw = st->iIconWidth > 4 ? st->iIconWidth : 48;
    int ih = st->iIconHeight > 4 ? st->iIconHeight : 48;
    double nx = (ev->x - sx) / sw;
    if (st->bShowButtons) {
        int hit = spectrum_engine_hit_test(iw, ih, nx);
        if (hit == 0) {
            st->bIsPlaying = !st->bIsPlaying;
        } else if (hit == 2) {
            int count = spectrum_engine_num_color_styles();
            if (count > 0) {
                int next = (st->iColorStyle + 1) % count;
                if (st->pStyleCombo && GTK_IS_COMBO_BOX(st->pStyleCombo)) {
                    gtk_combo_box_set_active(GTK_COMBO_BOX(st->pStyleCombo), next);
                } else {
                    st->iColorStyle = next;
                    _preview_sync_from_widgets(st);
                }
            }
        }
    } else {
        st->bIsPlaying = !st->bIsPlaying;
    }
    return TRUE;
}

static gboolean _on_preview_tick(gpointer data) {
    PreviewState *st = (PreviewState *)data;
    if (!st->pSpecArea) return FALSE;

    st->fPhase += 0.072;

    if (st->bShowButtons && st->fHoverNormX >= 0.0) {
        st->fHoverAlpha += (1.0 - st->fHoverAlpha) * 0.35;
        if (st->fHoverAlpha > 0.995) st->fHoverAlpha = 1.0;
        int iw = st->iIconWidth > 4 ? st->iIconWidth : 48;
        int ih = st->iIconHeight > 4 ? st->iIconHeight : 48;
        int hit = spectrum_engine_hit_test(iw, ih, st->fHoverNormX);
        int active_btn = (hit == -1) ? 0 : (hit == 0) ? 1 : (hit == 1) ? 2 : -1;
        for (int i = 0; i < 3; i++) {
            double target = (i == active_btn) ? 1.0 : 0.0;
            st->fBtnHover[i] += (target - st->fBtnHover[i]) * 0.35;
            if (fabs(st->fBtnHover[i] - target) < 0.005) st->fBtnHover[i] = target;
        }
    } else {
        st->fHoverAlpha *= 0.74;
        if (st->fHoverAlpha < 0.005) {
            st->fHoverAlpha = 0.0;
            st->fBtnHover[0] = st->fBtnHover[1] = st->fBtnHover[2] = 0.0;
        }
    }

    gtk_widget_queue_draw(st->pSpecArea);
    return TRUE;
}

static void _detach_weak_widget(GtkWidget **ppWidget, PreviewState *st) {
    if (*ppWidget != NULL) {
        g_signal_handlers_disconnect_by_data(*ppWidget, st);
        g_object_remove_weak_pointer(G_OBJECT(*ppWidget), (gpointer *)ppWidget);
        *ppWidget = NULL;
    }
}

static void _on_preview_destroy(G_GNUC_UNUSED GtkWidget *w, gpointer data) {
    PreviewState *st = (PreviewState *)data;
    if (st->iTimerId != 0) {
        g_source_remove(st->iTimerId);
        st->iTimerId = 0;
    }
    _detach_weak_widget(&st->pStyleCombo, st);
    for (int i = 0; i < 3; i++) {
        _detach_weak_widget(&st->pColorBtn[i], st);
    }
    _detach_weak_widget(&st->pShowButtonsCheck, st);
    _detach_weak_widget(&st->pNumBarsSpin, st);
    _detach_weak_widget(&st->pIconWidthSpin, st);
    _detach_weak_widget(&st->pIconHeightSpin, st);
    st->pSpecArea = NULL;
    st->pSizeLabel = NULL;
    st->pGradArea = NULL;
    g_free(st);
}

static void _attach_widget_signal(GSList *pWidgetList, const char *key,
                                  const char *sig, GtkWidget **ppOut, PreviewState *st) {
    CairoDockGroupKeyWidget *gkw = cairo_dock_gui_find_group_key_widget_in_list(pWidgetList, "Configuration", key);
    if (!gkw) return;
    GtkWidget *w = cairo_dock_gui_get_first_widget(gkw);
    if (!w) return;
    *ppOut = w;
    g_object_add_weak_pointer(G_OBJECT(w), (gpointer *)ppOut);
    g_signal_connect(w, sig, G_CALLBACK(_on_config_widget_changed), st);
}

static void _load_custom_widget(G_GNUC_UNUSED GldiModuleInstance *pInstance,
                                G_GNUC_UNUSED GKeyFile *pKeyFile,
                                GSList *pWidgetList) {
    CairoDockGroupKeyWidget *pPreviewKey =
        cairo_dock_gui_find_group_key_widget_in_list(pWidgetList, "Configuration", "preview");
    if (!pPreviewKey || !pPreviewKey->pKeyBox) return;

    PreviewState *st = g_new0(PreviewState, 1);
    st->iColorStyle = myConfig.iColorStyle;
    memcpy(st->fCustomColors, myConfig.fCustomColors, sizeof(st->fCustomColors));
    st->bShowButtons = myConfig.bShowButtons;
    st->iNumBars = myConfig.iNumBars > 0 ? myConfig.iNumBars : 28;
    st->fHoverNormX = -1.0;
    st->bIsPlaying = TRUE;

    _attach_widget_signal(pWidgetList, "color style",    "changed",       &st->pStyleCombo,       st);
    _attach_widget_signal(pWidgetList, "custom color 1", "color-set",     &st->pColorBtn[0],      st);
    _attach_widget_signal(pWidgetList, "custom color 2", "color-set",     &st->pColorBtn[1],      st);
    _attach_widget_signal(pWidgetList, "custom color 3", "color-set",     &st->pColorBtn[2],      st);
    _attach_widget_signal(pWidgetList, "show buttons",   "toggled",       &st->pShowButtonsCheck, st);
    _attach_widget_signal(pWidgetList, "num bars",       "value-changed", &st->pNumBarsSpin,      st);

    CairoDockGroupKeyWidget *pSizeKey =
        cairo_dock_gui_find_group_key_widget_in_list(pWidgetList, "Icon", "icon size");
    if (pSizeKey && pSizeKey->pSubWidgetList) {
        GtkWidget *w_spin = (GtkWidget *)pSizeKey->pSubWidgetList->data;
        if (w_spin) {
            st->pIconWidthSpin = w_spin;
            g_object_add_weak_pointer(G_OBJECT(w_spin), (gpointer *)&st->pIconWidthSpin);
            g_signal_connect(w_spin, "value-changed", G_CALLBACK(_on_config_widget_changed), st);
        }
        if (pSizeKey->pSubWidgetList->next) {
            GtkWidget *h_spin = (GtkWidget *)pSizeKey->pSubWidgetList->next->data;
            if (h_spin) {
                st->pIconHeightSpin = h_spin;
                g_object_add_weak_pointer(G_OBJECT(h_spin), (gpointer *)&st->pIconHeightSpin);
                g_signal_connect(h_spin, "value-changed", G_CALLBACK(_on_config_widget_changed), st);
            }
        }
    }

    GtkWidget *pVBox = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
    gtk_widget_set_margin_top(pVBox, 4);
    gtk_widget_set_margin_bottom(pVBox, 4);
    gtk_box_pack_start(GTK_BOX(pPreviewKey->pKeyBox), pVBox, TRUE, TRUE, 0);

    // Hint header
    GtkWidget *pHint = gtk_label_new(NULL);
    gtk_label_set_markup(GTK_LABEL(pHint),
        "<span size='small' alpha='70%'>Live Preview — hover for controls, click outside controls to cycle styles</span>");
    gtk_widget_set_halign(pHint, GTK_ALIGN_START);
    gtk_box_pack_start(GTK_BOX(pVBox), pHint, FALSE, FALSE, 0);

    // Live interactive dot-matrix spectrum canvas
    st->pSpecArea = gtk_drawing_area_new();
    gtk_widget_set_size_request(st->pSpecArea, 280, 56);
    gtk_widget_add_events(st->pSpecArea,
        GDK_POINTER_MOTION_MASK | GDK_LEAVE_NOTIFY_MASK | GDK_BUTTON_PRESS_MASK);
    g_signal_connect(st->pSpecArea, "draw", G_CALLBACK(_on_preview_spec_draw), st);
    g_signal_connect(st->pSpecArea, "motion-notify-event", G_CALLBACK(_on_preview_motion), st);
    g_signal_connect(st->pSpecArea, "leave-notify-event", G_CALLBACK(_on_preview_leave), st);
    g_signal_connect(st->pSpecArea, "button-press-event", G_CALLBACK(_on_preview_button_press), st);
    gtk_box_pack_start(GTK_BOX(pVBox), st->pSpecArea, FALSE, FALSE, 0);

    // Live Icon size readout + hint pointing to the Icon tab
    st->pSizeLabel = gtk_label_new(NULL);
    gtk_widget_set_halign(st->pSizeLabel, GTK_ALIGN_START);
    gtk_box_pack_start(GTK_BOX(pVBox), st->pSizeLabel, FALSE, FALSE, 0);

    // Continuous 5-stop transition gradient strip
    st->pGradArea = gtk_drawing_area_new();
    gtk_widget_set_size_request(st->pGradArea, -1, 11);
    g_signal_connect(st->pGradArea, "draw", G_CALLBACK(_on_preview_grad_draw), st);
    gtk_box_pack_start(GTK_BOX(pVBox), st->pGradArea, FALSE, FALSE, 0);

    // 5 labeled transition swatches (Bottom, Trans 1, Middle, Trans 2, Top / Hover)
    static const char *kStopNames[5] = {"Bottom", "Trans 1", "Middle", "Trans 2", "Top/Hover"};
    GtkWidget *pStopGrid = gtk_grid_new();
    gtk_grid_set_column_homogeneous(GTK_GRID(pStopGrid), TRUE);
    gtk_grid_set_column_spacing(GTK_GRID(pStopGrid), 6);
    for (int i = 0; i < 5; i++) {
        GtkWidget *pCell = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        st->pSwatchArea[i] = gtk_drawing_area_new();
        gtk_widget_set_size_request(st->pSwatchArea[i], 12, 12);
        gtk_widget_set_valign(st->pSwatchArea[i], GTK_ALIGN_CENTER);
        g_object_set_data(G_OBJECT(st->pSwatchArea[i]), "swatch-idx", GINT_TO_POINTER(i));
        g_signal_connect(st->pSwatchArea[i], "draw", G_CALLBACK(_on_preview_swatch_draw), st);
        gtk_box_pack_start(GTK_BOX(pCell), st->pSwatchArea[i], FALSE, FALSE, 0);

        GtkWidget *pTextCol = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        GtkWidget *pName = gtk_label_new(NULL);
        char name_markup[64];
        g_snprintf(name_markup, sizeof(name_markup), "<span size='x-small' alpha='70%%'>%s</span>", kStopNames[i]);
        gtk_label_set_markup(GTK_LABEL(pName), name_markup);
        gtk_widget_set_halign(pName, GTK_ALIGN_START);
        gtk_box_pack_start(GTK_BOX(pTextCol), pName, FALSE, FALSE, 0);

        st->pHexLabel[i] = gtk_label_new(NULL);
        gtk_widget_set_halign(st->pHexLabel[i], GTK_ALIGN_START);
        gtk_box_pack_start(GTK_BOX(pTextCol), st->pHexLabel[i], FALSE, FALSE, 0);

        gtk_box_pack_start(GTK_BOX(pCell), pTextCol, TRUE, TRUE, 0);
        gtk_grid_attach(GTK_GRID(pStopGrid), pCell, i, 0, 1, 1);
    }
    gtk_box_pack_start(GTK_BOX(pVBox), pStopGrid, FALSE, FALSE, 0);

    _preview_sync_from_widgets(st);
    st->iTimerId = g_timeout_add(33, _on_preview_tick, st);
    g_signal_connect(pVBox, "destroy", G_CALLBACK(_on_preview_destroy), st);

    gtk_widget_show_all(pVBox);
}

/* ---------- Applet Configuration & Lifecycle ---------- */

CD_APPLET_GET_CONFIG_BEGIN
    gdouble def_c1[3] = {1.00, 0.17, 0.84};
    gdouble def_c2[3] = {0.49, 0.30, 1.00};
    gdouble def_c3[3] = {0.00, 0.90, 1.00};
    myConfig.iColorStyle  = CD_CONFIG_GET_INTEGER_WITH_DEFAULT("Configuration", "color style", 0);
    CD_CONFIG_GET_COLOR_RGB_WITH_DEFAULT("Configuration", "custom color 1", &myConfig.fCustomColors[0], def_c1);
    CD_CONFIG_GET_COLOR_RGB_WITH_DEFAULT("Configuration", "custom color 2", &myConfig.fCustomColors[3], def_c2);
    CD_CONFIG_GET_COLOR_RGB_WITH_DEFAULT("Configuration", "custom color 3", &myConfig.fCustomColors[6], def_c3);
    myConfig.bShowButtons = CD_CONFIG_GET_BOOLEAN_WITH_DEFAULT("Configuration", "show buttons", TRUE);
    myConfig.iNumBars     = CD_CONFIG_GET_INTEGER_WITH_DEFAULT("Configuration", "num bars", 28);
    myConfig.fSensitivity = CD_CONFIG_GET_DOUBLE_WITH_DEFAULT("Configuration", "sensitivity", 1.0);
CD_APPLET_GET_CONFIG_END

CD_APPLET_RESET_CONFIG_BEGIN
CD_APPLET_RESET_CONFIG_END

CD_APPLET_RESET_DATA_BEGIN
    if (myData.iTimerId != 0) {
        g_source_remove(myData.iTimerId);
        myData.iTimerId = 0;
    }
    if (myData.pEngine != NULL) {
        spectrum_engine_free(myData.pEngine);
        myData.pEngine = NULL;
    }
CD_APPLET_RESET_DATA_END

static gboolean _on_tick(GldiModuleInstance *myApplet) {
    if (!myData.pEngine || !myIcon || !myContainer) return TRUE;

    char szTitle[256];
    if (spectrum_engine_poll_title(myData.pEngine, &myData.uTitleVersion, szTitle, sizeof(szTitle))) {
        CD_APPLET_SET_NAME_FOR_MY_ICON(szTitle);
    }

    int iWidth = 0, iHeight = 0;
    CD_APPLET_GET_MY_ICON_EXTENT(&iWidth, &iHeight);
    if (iWidth <= 0 || iHeight <= 0) return TRUE;

    double hover_norm_x = myConfig.bShowButtons ? _get_pointer_norm_x(TRUE) : -1.0;

    CD_APPLET_START_DRAWING_MY_ICON_OR_RETURN_CAIRO(TRUE);
    spectrum_engine_draw(myData.pEngine, myDrawContext, iWidth, iHeight,
                         myConfig.iColorStyle, myConfig.fCustomColors,
                         myConfig.bShowButtons ? 1 : 0, hover_norm_x);
    CD_APPLET_FINISH_DRAWING_MY_ICON_CAIRO;
    return TRUE;
}

CD_APPLET_ON_CLICK_BEGIN
    if (myConfig.bShowButtons) {
        double norm_x = _get_pointer_norm_x(FALSE);
        int iWidth = 0, iHeight = 0;
        CD_APPLET_GET_MY_ICON_EXTENT(&iWidth, &iHeight);
        if (norm_x >= 0.0 && iWidth > 0 && iHeight > 0) {
            int btn = spectrum_engine_hit_test(iWidth, iHeight, norm_x);
            if (btn == -1) {
                cairo_dock_launch_command("playerctl previous");
            } else if (btn == 0) {
                cairo_dock_launch_command("playerctl play-pause");
            } else if (btn == 1) {
                cairo_dock_launch_command("playerctl next");
            } else {
                _cycle_color_style();
            }
        }
    } else {
        cairo_dock_launch_command("playerctl play-pause");
    }
CD_APPLET_ON_CLICK_END

CD_APPLET_ON_MIDDLE_CLICK_BEGIN
    _cycle_color_style();
CD_APPLET_ON_MIDDLE_CLICK_END

CD_APPLET_INIT_BEGIN
    myData.uTitleVersion = 0;
    myData.pEngine = spectrum_engine_new(myConfig.iNumBars, myConfig.fSensitivity);
    CD_APPLET_REGISTER_FOR_CLICK_EVENT;
    CD_APPLET_REGISTER_FOR_MIDDLE_CLICK_EVENT;
    myData.iTimerId = g_timeout_add(33, (GSourceFunc)_on_tick, myApplet);
CD_APPLET_INIT_END

CD_APPLET_STOP_BEGIN
    CD_APPLET_UNREGISTER_FOR_CLICK_EVENT;
    CD_APPLET_UNREGISTER_FOR_MIDDLE_CLICK_EVENT;
    if (myData.iTimerId != 0) {
        g_source_remove(myData.iTimerId);
        myData.iTimerId = 0;
    }
    if (myData.pEngine != NULL) {
        spectrum_engine_free(myData.pEngine);
        myData.pEngine = NULL;
    }
CD_APPLET_STOP_END

CD_APPLET_RELOAD_BEGIN
    if (CD_APPLET_MY_CONFIG_CHANGED && myData.pEngine != NULL) {
        spectrum_engine_update_config(myData.pEngine, myConfig.iNumBars, myConfig.fSensitivity);
    }
CD_APPLET_RELOAD_END

CD_APPLET_DEFINE2_BEGIN("Spectrum",
    CAIRO_DOCK_MODULE_DEFAULT_FLAGS,
    CAIRO_DOCK_CATEGORY_APPLET_ACCESSORY,
    "Real-time dot-matrix audio spectrum visualizer with PipeWire/PulseAudio capture and AVX2 DSP.\n"
    "Hover for media controls (Previous / Play-Pause / Next) | Click spectrum outside controls: Cycle color style.",
    "Mike Parella")
    CD_APPLET_DEFINE_COMMON_APPLET_INTERFACE
    pInterface->load_custom_widget = _load_custom_widget;
CD_APPLET_DEFINE2_END
