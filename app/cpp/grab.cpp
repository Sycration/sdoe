#include "grab.h"

#include <QtGui/QGuiApplication>
#include <QtGui/QImage>
#include <QtQuick/QQuickWindow>

bool sdoeGrabWindow(const QString &name, const QString &path)
{
    for (QWindow *w : QGuiApplication::topLevelWindows()) {
        auto *qw = qobject_cast<QQuickWindow *>(w);
        if (qw && qw->isVisible() && qw->objectName() == name) {
            // Renders the scene, including popups and dialogs on its overlay.
            return qw->grabWindow().save(path);
        }
    }
    return false;
}
