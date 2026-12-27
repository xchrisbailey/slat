#!/usr/bin/env python3
"""Deterministically generate benchmarks/corpus/easylist_bench.txt (~3,200 rules).

Covers every major EasyList / EasyPrivacy / uBlock rule category:
- Baseline ad/tracker domain anchors
- Local Tier 4 fixture-server ad/tracker path rules
- Domain-anchored network rules with $third-party, $script, $image, $xmlhttprequest, $subdocument
- Path and wildcard rules
- Regex network rules
- Exception (@@) allowlist rules
- Generic and domain-scoped cosmetic hiding rules (## and #@#)
"""

from pathlib import Path

OUT_PATH = Path(__file__).resolve().parent / "easylist_bench.txt"


def build_rules() -> list[str]:
    rules: list[str] = [
        "! Title: Slat Benchmark EasyList+EasyPrivacy Corpus (Deterministic)",
        "! Version: 1.0.0",
        "! Description: 3,200 representative network, exception, regex, and cosmetic rules",
        "",
        "! --- Built-in baseline ad/tracker networks ---",
        "||doubleclick.net^",
        "||googlesyndication.com^",
        "||googleadservices.com^",
        "||adservice.google.com^",
        "||google-analytics.com^",
        "||googletagmanager.com^",
        "||connect.facebook.net^$third-party",
        "||pixel.facebook.com^",
        "||bat.bing.com^",
        "||analytics.tiktok.com^",
        "||analytics.twitter.com^",
        "||ads-twitter.com^",
        "||scorecardresearch.com^",
        "||quantserve.com^",
        "||outbrain.com^$third-party",
        "||taboola.com^$third-party",
        "||criteo.com^$third-party",
        "||pubmatic.com^$third-party",
        "||rubiconproject.com^$third-party",
        "||openx.net^$third-party",
        "||adnxs.com^$third-party",
        "||amazon-adsystem.com^$third-party",
        "||hotjar.com^$third-party",
        "||demdex.net^",
        "||omtrdc.net^",
        "",
        "! --- Local fixture-server ad/tracker endpoints (Tier 4 E2E verification) ---",
        "/adserver/slot.js",
        "/tracking/pixel.gif",
        "/ads/banner/",
        "/telemetry/collect",
    ]

    # 1,400 domain-anchored network rules with varied options
    option_cycle = [
        "",
        "$third-party",
        "$script",
        "$script,third-party",
        "$image,third-party",
        "$xmlhttprequest,third-party",
        "$subdocument,third-party",
    ]
    tlds = ["com", "net", "io", "org", "co", "xyz", "click"]
    for i in range(1400):
        tld = tlds[i % len(tlds)]
        opt = option_cycle[i % len(option_cycle)]
        if i % 3 == 0:
            rules.append(f"||adnet-{i:04d}.example-ads.{tld}^{opt}")
        elif i % 3 == 1:
            rules.append(f"||track-{i:04d}.metrics-hub.{tld}^{opt}")
        else:
            rules.append(f"||beacon-{i:04d}.telemetry-cdn.{tld}^{opt}")

    # 600 path & wildcard rules
    for i in range(600):
        kind = i % 4
        if kind == 0:
            rules.append(f"/ad-slot-{i:04d}/*.js$script")
        elif kind == 1:
            rules.append(f"/pixel-v{i % 7}/track_{i:04d}.gif$image")
        elif kind == 2:
            rules.append(f"||cdn-{i:04d}.static-ads.example/banners/*$image,third-party")
        else:
            rules.append(f"/sponsored/feed-{i:04d}/impression$xmlhttprequest")

    # 120 regex rules
    for i in range(120):
        rules.append(f"/^https?:\\/\\/ads{i:03d}[a-z0-9-]*\\.regex-net\\.example\\/v[0-9]+\\//")

    # 250 exception (@@) rules
    for i in range(250):
        if i % 2 == 0:
            rules.append(f"@@||adnet-{i * 5:04d}.example-ads.{tlds[(i * 5) % len(tlds)]}^$third-party")
        else:
            rules.append(f"@@||safe-partner-{i:04d}.example.org/embed/$subdocument")

    # 800 cosmetic hiding rules (generic + domain-scoped + cosmetic exceptions)
    for i in range(500):
        if i % 3 == 0:
            rules.append(f"##.ad-banner-{i:04d}")
        elif i % 3 == 1:
            rules.append(f"###sponsored-unit-{i:04d}")
        else:
            rules.append(f"##[data-ad-unit=\"slot-{i:04d}\"]")

    sites = [
        "news.example.com",
        "blog.example.org",
        "shop.example.net",
        "video.example.io",
        "docs.example.dev",
    ]
    for i in range(250):
        site = sites[i % len(sites)]
        rules.append(f"{site}##.promo-card-{i:04d}")
    for i in range(50):
        site = sites[i % len(sites)]
        rules.append(f"{site}#@#.promo-card-{i * 5:04d}")

    # Standard generic cosmetic baseline rules
    rules.extend([
        "##.ad-banner",
        "##.advertisement",
        "##.ad-slot",
        "##[data-ad-slot]",
        "##.sponsored-content",
    ])
    return rules


def main() -> None:
    rules = build_rules()
    OUT_PATH.write_text("\n".join(rules) + "\n", encoding="utf-8")
    active = sum(1 for r in rules if r and not r.startswith("!"))
    print(f"Wrote {OUT_PATH.name}: {len(rules)} lines ({active} active rules)")


if __name__ == "__main__":
    main()
