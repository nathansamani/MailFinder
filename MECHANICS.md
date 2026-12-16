# How the original works, and what this version does

Sources: the installer was unpacked without running it (800 files, every checksum verified).
- **Main program** (AtomicEmailHunter.exe): its code is encrypted by a commercial protector (empty section names, entropy 8.0, `.adata`). It was not broken open. Its screens, default values and text files are readable and were used.
- **Mailbox plugin** (MailboxSearch_com.dll, same authors, not protected): its address detector was decompiled. Addresses below are in that file. Using it as the model for the main program's detector is an inference.

## Read in the original
| Rule | Value | Where |
|---|---|---|
| Letters allowed before the @ | a-z A-Z 0-9 - _ . | table 0x6d9b20, used at 0x6d9afd |
| Letters allowed after the @ | a-z A-Z 0-9 - . | table 0x6d9bd0, used at 0x6d9bad |
| Longest run scanned each side of the @ | 55 (0x37) | function 0x6db260 |
| Known endings | com net org museum name info edu pro biz mil arpa coop gov int nato aero jobs asia cat mobi tel travel xxx | function 0x6d9da4, texts 0x6da564-0x6da750 |
| "(at)" and "(dot)" spellings turned back into @ and . | word lists | function 0x6da918, files sobakawords / dotwords |
| Addresses to ignore | word list | emailstrtoskip_def.dat |
| Pages to ignore | word list | urlstrtoskip_def.dat |
| Pages read at once | 10 | settings screen, ed_threads |
| Attempts per page | 3 | settings screen, ed_retries |
| Wait per page | 60 s | settings screen, ed_tout |
| Give up on a site after timeouts | 3 | settings screen, ed_skiptimeoutdomain |
| Depth, same site / other sites | 7 / 3 | advanced search screen, ed_depth / ed_extdepth |
| Search types | Fast (default), Detailed | rb_simple, rb_complex |
| Follow robots.txt | off | settings screen, cb_robots |

## Deliberate differences
- "+" is also accepted before the @ (common in real addresses).
- Wait per page 20 s instead of 60 s, so a dead site doesn't hold the search.
- robots.txt is always followed. Visits to one site are spaced by 0.3 s.
- Depth is replaced by a page budget per site, contact and legal pages first.
- Sources: the original polls search engines. Brave and Bing forbid automatic searches in their robots.txt, and refused or returned unrelated results, so they aren't used. This version uses the State's open company register (activity code + town), the DuckDuckGo HTML page (stops when asked to), and OpenStreetMap.
- A company's website is guessed from its name (.fr, .com) and kept only if the site mentions the trade.
- Cloudflare-protected addresses are not decoded: the site's owner chose to hide them from robots.
- Left out: Facebook, Twitter, LinkedIn, Yelp, YouTube and mailbox searches, proxies, licence screens, pause.

## Choices of this version (not in the original)
Fast: 300 companies, 120 sites, 5 pages per site. Detailed: 2000 companies, 600 sites, 12 pages per site.
Trade to activity-code table: the official NAF rév. 2 list, matched by hand.

## Not verified
- OpenStreetMap: its server was overloaded (502) during every test; only the reading code exists, never seen with a live answer.
- DuckDuckGo: refused this computer (202) during the final tests, after many trial requests; it did answer the first ones.
