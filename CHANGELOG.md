# Changelog

## [0.3.0](https://github.com/azizcakmk/cachevane/compare/v0.2.0...v0.3.0) (2026-12-11)


### Features

* **app:** compare each disk's free space before and after cleaning ([306dff4](https://github.com/azizcakmk/cachevane/commit/306dff49bab7b60060029b5f4c7f7f98220dc0d8))
* **cli:** show each disk's free space before and after cleaning ([c6b87a9](https://github.com/azizcakmk/cachevane/commit/c6b87a987479fb75363a3531a0402078065b708f))
* **core:** list disks one by one and compare free space before and after ([1db53c4](https://github.com/azizcakmk/cachevane/commit/1db53c4f384fbc2fc9d8a901f1ea9e0094c5c5e9))


### Bug Fixes

* **core:** ignore case when matching skipped folder names on Windows ([d454ec3](https://github.com/azizcakmk/cachevane/commit/d454ec30a6f9051d402f4eea3605fc642c72297e))


### Performance Improvements

* **core:** make scans much faster ([42316e1](https://github.com/azizcakmk/cachevane/commit/42316e18a1a910369f60e00528e65cb8714c42e4))
* **core:** measure global cache folders in parallel ([e0892d9](https://github.com/azizcakmk/cachevane/commit/e0892d9f84a016dcfd4dd28d24650281284de30e))
* **core:** run git tracked-file checks for different repos in parallel ([63c08e5](https://github.com/azizcakmk/cachevane/commit/63c08e5aecc840915c264ed32777906675f4de1a))
* **core:** size folders from directory listings instead of per-file lookups ([da8f61a](https://github.com/azizcakmk/cachevane/commit/da8f61a92ae82e2aa3d280e8772c2e0d3aa0ba84))
* **core:** walk project trees with std::fs and rayon ([50ed889](https://github.com/azizcakmk/cachevane/commit/50ed88963ae70b2b64fddc8bd3fc778418f464e7))
