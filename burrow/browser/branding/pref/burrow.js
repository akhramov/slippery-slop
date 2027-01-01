
// Burrow's own, after Firefox's since the last ones count.

// Mozilla should get no reports from, and do no experiments with, a program that is not its own.
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("datareporting.healthreport.uploadEnabled", false);
pref("datareporting.usage.uploadEnabled", false);
pref("app.normandy.enabled", false);
pref("app.shield.optoutstudies.enabled", false);
pref("nimbus.rollouts.enabled", false);

// Nor should it show Mozilla's advertisements.
pref("browser.topsites.contile.enabled", false);
pref("browser.newtabpage.activity-stream.showSponsored", false);
pref("browser.newtabpage.activity-stream.showSponsoredTopSites", false);
pref("browser.newtabpage.activity-stream.unifiedAds.tiles.enabled", false);
pref("browser.newtabpage.activity-stream.unifiedAds.spocs.enabled", false);

// Sites look for "Firefox/" before they send what it can do.
pref("general.useragent.compatMode.firefox", true);
