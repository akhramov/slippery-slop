/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "nsAppShell.h"

#include "HeadlessScreenHelper.h"
#include "mozilla/Hal.h"
#include "mozilla/widget/ScreenManager.h"
#include "gfxPlatform.h"
#include "nsWindow.h"
#include "nsXULAppAPI.h"

using namespace mozilla;
using namespace mozilla::widget;

static nsAppShell* gAppShell;

nsAppShell::nsAppShell()
    : mLock("nsAppShell.mLock"), mWake(mLock, "nsAppShell.mWake") {
  gAppShell = this;
}

nsAppShell::~nsAppShell() {
  hal::Shutdown();
  gAppShell = nullptr;
}

nsresult nsAppShell::Init() {
  hal::Init();
  nsresult rv = nsBaseAppShell::Init();
  if (NS_SUCCEEDED(rv) && XRE_IsParentProcess()) {
    if (gfxPlatform::IsHeadless()) {
      ScreenManager::GetSingleton().SetHelper(
          MakeUnique<HeadlessScreenHelper>());
    } else if (rio_open()) {
      nsWindow::Listen();
    } else {
      fprintf(stderr, "Firefox needs a window in rio, or --headless.\n");
      return NS_ERROR_FAILURE;
    }
  }
  return rv;
}

void nsAppShell::Post(std::function<void()>&& aEvent) {
  if (!gAppShell) {
    return;
  }
  MutexAutoLock lock(gAppShell->mLock);
  gAppShell->mEvents.push_back(std::move(aEvent));
  gAppShell->mWake.Notify();
}

void nsAppShell::ScheduleNativeEventCallback() {
  MutexAutoLock lock(mLock);
  mCallback = true;
  mWake.Notify();
}

bool nsAppShell::ProcessNextNativeEvent(bool aMayWait) {
  std::function<void()> event;
  {
    MutexAutoLock lock(mLock);
    while (!mCallback && mEvents.empty()) {
      if (!aMayWait) {
        return false;
      }
      mWake.Wait();
    }
    if (mCallback) {
      mCallback = false;
    } else {
      event = std::move(mEvents.front());
      mEvents.pop_front();
    }
  }
  if (event) {
    event();
  } else {
    NativeEventCallback();
  }
  return true;
}
