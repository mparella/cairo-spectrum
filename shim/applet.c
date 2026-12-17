#include <cairo-dock.h>
#include <stdint.h>
#include <stddef.h>

typedef struct SpectrumEngine SpectrumEngine;
extern SpectrumEngine *spectrum_engine_new(int num_bars, double sensitivity);
extern void spectrum_engine_update_config(SpectrumEngine *eng, int num_bars, double sensitivity);
extern int spectrum_engine_hit_test(int width, int height, double norm_x);
extern void spectrum_engine_draw(SpectrumEngine *eng, cairo_t *cr, int width, int height,
                                 int color_style, int show_buttons, double hover_norm_x);
extern int spectrum_engine_poll_title(SpectrumEngine *eng, uint64_t *last_version, char *buf, size_t buf_len);
extern void spectrum_engine_free(SpectrumEngine *eng);

typedef struct _AppletConfig {
    gint iColorStyle;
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

CD_APPLET_GET_CONFIG_BEGIN
    myConfig.iColorStyle  = CD_CONFIG_GET_INTEGER_WITH_DEFAULT("Configuration", "color style", 0);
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
                         myConfig.iColorStyle, myConfig.bShowButtons ? 1 : 0, hover_norm_x);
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
            }
        }
    } else {
        cairo_dock_launch_command("playerctl play-pause");
    }
CD_APPLET_ON_CLICK_END

CD_APPLET_ON_MIDDLE_CLICK_BEGIN
    myConfig.iColorStyle = (myConfig.iColorStyle + 1) % 3;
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

CD_APPLET_DEFINITION2("Spectrum",
    CAIRO_DOCK_MODULE_DEFAULT_FLAGS,
    CAIRO_DOCK_CATEGORY_APPLET_ACCESSORY,
    "Real-time dot-matrix audio spectrum visualizer with PipeWire/PulseAudio capture and AVX2 DSP.\n"
    "Hover to show media controls (Previous / Play-Pause / Next) | Middle-click: Cycle color style.",
    "Mike Parella")
