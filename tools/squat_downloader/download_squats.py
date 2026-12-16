#!/usr/bin/env python3
"""
Download squat videos from YouTube using yt-dlp.

This script performs searches on YouTube (via yt-dlp's `ytsearch`) and downloads
the top N results for each query. It supports simple filtering by duration and
keeps a download archive to avoid duplicates.

Notes:
- Bad-form downloads are filed using search-result titles/descriptions and
    category-specific queries. This is a metadata heuristic, not visual analysis.
- Use queries such as "proper squat form", "bad squat form", "squat mistake",
    etc. to collect both good and bad examples.
"""

from __future__ import annotations

import argparse
import os
import re
from typing import Any, List, Optional, Tuple

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))

try:
    from yt_dlp import YoutubeDL
except Exception:
    print("ERROR: yt-dlp is required. Install with: pip install -r requirements.txt")
    raise


def build_queries(good: int, bad: int) -> List[tuple[str, int, str]]:
    # Default queries. Users can also pass custom queries via --queries
    good_queries = [
        "proper squat form",
        "how to squat correctly",
        "perfect squat technique",
        "squat demonstration",
    ]
    bad_queries = [
        "bad squat form",
        "squat mistakes",
        "wrong squat technique",
        "knees caving squat",
        "squat knee valgus",
        "excessive forward lean squat",
        "shallow squat insufficient depth",
        "multiple squat form mistakes",
    ]

    qlist: List[tuple[str, int, str]] = []
    for q in good_queries:
        qlist.append((q + " exercise", good, "good"))
    category_by_query = {
        "knees caving squat": "bad/knee_valgus",
        "squat knee valgus": "bad/knee_valgus",
        "excessive forward lean squat": "bad/excessive_forward_lean",
        "shallow squat insufficient depth": "bad/insufficient_depth",
        "multiple squat form mistakes": "bad/mixed",
    }
    for q in bad_queries:
        label = category_by_query.get(q, "bad")
        qlist.append((q + " exercise", bad, label))
    return qlist


BAD_CATEGORIES = {
    "knee_valgus",
    "excessive_forward_lean",
    "insufficient_depth",
}

BAD_FORM_PATTERNS = {
    "knee_valgus": re.compile(
        r"\b(knee valgus|knees? (caving|cave|collapsing|collapse|falling) (in|inward)|knees? buckle)\b",
        re.IGNORECASE,
    ),
    "excessive_forward_lean": re.compile(
        r"\b(excessive forward lean|forward lean|leaning too far forward|chest (falls|leaning) forward)\b",
        re.IGNORECASE,
    ),
    "insufficient_depth": re.compile(
        r"\b(shallow squat|insufficient depth|not (squatting )?deep enough|not hitting depth|poor squat depth)\b",
        re.IGNORECASE,
    ),
}


def sanitize_folder(name: str) -> str:
    value = name.lower()
    value = re.sub(r"[^a-z0-9]+", "_", value)
    value = re.sub(r"_+", "_", value)
    return value.strip("_")[:120] or "query"


def classify_bad_category(title: str, description: str, fallback: str) -> str:
    """Classify a bad-form result from its searchable metadata, not visual pose."""
    text = f"{title} {description}"
    matched = [
        category
        for category, pattern in BAD_FORM_PATTERNS.items()
        if pattern.search(text)
    ]
    if len(matched) > 1:
        return "mixed"
    if matched:
        return matched[0]
    if fallback.startswith("bad/"):
        category = fallback.removeprefix("bad/")
        if category in BAD_CATEGORIES or category == "mixed":
            return category
    return "other"


def download_for_query(
    ydl: YoutubeDL,
    query: str,
    per_query: int,
    min_dur: Optional[int],
    max_dur: Optional[int],
    output_dir: str,
    label: str,
    separate: bool,
):
    search_str = f"ytsearch{per_query}:{query}"
    print(f"Searching: {query} -> retrieving up to {per_query} results")

    try:
        info = ydl.extract_info(search_str, download=False)
    except Exception as e:
        print(f"Search failed for '{query}': {e}")
        return

    entries = info.get('entries') or []
    entries_to_download = []
    for entry in entries:
        if not entry:
            continue
        duration = entry.get('duration')
        if min_dur is not None and duration is not None and duration < min_dur:
            print(f" Skipping {entry.get('id')} (too short: {duration}s)")
            continue
        if max_dur is not None and duration is not None and duration > max_dur:
            print(f" Skipping {entry.get('id')} (too long: {duration}s)")
            continue
        url = entry.get('webpage_url') or entry.get('url')
        if url:
            entries_to_download.append((url, entry))

    if not entries_to_download:
        print(f" No candidate videos for query: {query}")
        return

    for url, entry in entries_to_download:
        if not separate:
            dest_dir = output_dir
        elif label == "good":
            dest_dir = os.path.join(output_dir, "good")
        elif label == "bad" or label.startswith("bad/"):
            category = classify_bad_category(
                entry.get("title") or "",
                entry.get("description") or "",
                label,
            )
            dest_dir = os.path.join(output_dir, "bad", category)
        else:
            dest_dir = os.path.join(output_dir, sanitize_folder(query))
        os.makedirs(dest_dir, exist_ok=True)
        ydl.params["outtmpl"] = os.path.join(dest_dir, "%(id)s.%(ext)s")
        try:
            print(f" Downloading to {dest_dir}: {url}")
            ydl.download([url])
        except Exception as e:
            print(f"  Failed to download {url}: {e}")


def main():
    parser = argparse.ArgumentParser(description="Search and download squat videos using yt-dlp")
    parser.add_argument('--output-dir', '-o', default='squat_videos', help='Directory to save videos')
    parser.add_argument('--per-query', '-n', type=int, default=5, help='Number of results per query to consider')
    parser.add_argument('--good-count', type=int, default=3, help='Multiplier for good-form queries')
    parser.add_argument('--bad-count', type=int, default=3, help='Multiplier for bad-form queries')
    parser.add_argument('--queries', '-q', nargs='*', help='Custom search queries to run (overrides built-in queries if provided)')
    parser.add_argument('--min-duration', type=int, help='Minimum video duration in seconds to download')
    parser.add_argument('--max-duration', type=int, default=900, help='Maximum video duration in seconds to download (default: 900 / 15 minutes)')
    parser.add_argument('--archive', default=None, help='Download archive file to avoid duplicates (default: tools/squat_downloader/squat_downloads_archive.txt)')
    parser.add_argument('--quiet', action='store_true', help='Suppress verbose output from yt-dlp')
    parser.add_argument('--separate', action=argparse.BooleanOptionalAction, default=True, help='Separate into good/ and bad/<fault>/ folders (can use --no-separate to disable)')
    args = parser.parse_args()

    os.makedirs(args.output_dir, exist_ok=True)

    archive_path = args.archive or os.path.join(SCRIPT_DIR, 'squat_downloads_archive.txt')

    # Prefix custom queries with "good:", "bad:", or "bad/<category>:".
    if args.queries:
        query_list: List[Tuple[str, int, str]] = []
        for q in args.queries:
            if ':' in q:
                prefix, rest = q.split(':', 1)
                label = prefix.strip().lower()
                if label in {"good", "bad", "bad/mixed"} or label in {
                    f"bad/{category}" for category in BAD_CATEGORIES
                }:
                    query_list.append((rest.strip(), args.per_query, label))
                else:
                    query_list.append((q, args.per_query, 'custom'))
            else:
                query_list.append((q, args.per_query, 'custom'))
    else:
        query_list = build_queries(args.good_count, args.bad_count)

    for q, perq, label in query_list:
        ydl_opts: Any = {
            # Request video-only to avoid downloading audio stream
            'format': 'bestvideo/best',
            'outtmpl': os.path.join(args.output_dir, '%(id)s.%(ext)s'),
            'noplaylist': True,
            'ignoreerrors': True,
            'merge_output_format': 'mp4',
            'download_archive': archive_path,
        }
        if args.quiet:
            ydl_opts['quiet'] = True

        with YoutubeDL(ydl_opts) as ydl:
            download_for_query(
                ydl,
                q,
                perq,
                args.min_duration,
                args.max_duration,
                args.output_dir,
                label,
                args.separate,
            )


if __name__ == '__main__':
    main()
