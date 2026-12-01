// Development aid: pictures of top-level windows for the screenshot tour.
#pragma once

#include <QtCore/QString>

// Saves a picture of the visible top-level Qt Quick window whose object
// name is `name` to `path`; false when there is no such window or the file
// cannot be written.
bool sdoeGrabWindow(const QString &name, const QString &path);
