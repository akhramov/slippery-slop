/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_nsAppShell_h
#define widget_plan9_nsAppShell_h

#include <deque>
#include <functional>

#include "mozilla/CondVar.h"
#include "mozilla/Mutex.h"
#include "nsBaseAppShell.h"

// The main thread sleeps on a condition variable. Threads that read the mouse,
// the keyboard and the window's messages hand over what they got with Post().
class nsAppShell final : public nsBaseAppShell {
 public:
  nsAppShell();
  nsresult Init();

  // Runs aEvent on the main thread, as a native event. From any thread.
  static void Post(std::function<void()>&& aEvent);

 protected:
  ~nsAppShell() override;
  void ScheduleNativeEventCallback() override;
  bool ProcessNextNativeEvent(bool aMayWait) override;

 private:
  mozilla::Mutex mLock;
  mozilla::CondVar mWake;
  bool mCallback MOZ_GUARDED_BY(mLock) = false;
  std::deque<std::function<void()>> mEvents MOZ_GUARDED_BY(mLock);
};

#endif
