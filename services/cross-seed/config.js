const env = process.env;

function getTrackerConfigs() {
    const trackers = [];
    for (let n = 0; ; n++) {
        const name = env[`TRACKER_${n}_NAME`];
        if (!name) break;
        const displayName = env[`TRACKER_${n}_DISPLAY_NAME`] || name;
        const prowlarrIndexerIds = (env[`TRACKER_${n}_PROWLARR_INDEXER_IDS`] || "")
            .split(",")
            .map((id) => id.trim())
            .filter(Boolean);
        const crossSeedEnabled = env[`TRACKER_${n}_CROSS_SEED_ENABLED`] === "true";
        const category = env[`TRACKER_${n}_CATEGORY`] || name;

        if (crossSeedEnabled && prowlarrIndexerIds.length > 0) {
            trackers.push({ name, displayName, prowlarrIndexerIds, category });
        }
    }
    return trackers;
}

const trackerConfigs = getTrackerConfigs();
const allIndexerIds = trackerConfigs.flatMap((t) => t.prowlarrIndexerIds);
const categories = trackerConfigs.map((t) => t.category);

module.exports = {
    apiKey: env.CROSS_SEED_API_KEY,
    torznab: allIndexerIds.map((id) => `http://prowlarr:9696/${id}/api?apikey=${env.PROWLARR_API_KEY}`),
    sonarr: [`http://sonarr:8989/?apikey=${env.SONARR_API_KEY}`],
    radarr: [`http://radarr:7878/?apikey=${env.RADARR_API_KEY}`],
    host: "0.0.0.0",
    port: 2468,
    torrentClients: [
        `qbittorrent:http://${encodeURIComponent(env.QBITTORRENT_USER)}:${encodeURIComponent(env.QBITTORRENT_PASSWORD)}@gluetun:8080`,
    ],
    useClientTorrents: true,
    linkCategory: "farm",
    linkDirs: categories.map((cat) => `/data/torrents/cross-seed/${cat}`),
    linkType: "hardlink",
    flatLinking: false,
    matchMode: "flexible",
    skipRecheck: true,
    includeSingleEpisodes: true,
    includeNonVideos: true,
    seasonFromEpisodes: 1,
    excludeOlder: "15 days",
    excludeRecentSearch: "3 days",
    action: "inject",
    duplicateCategories: false,
    rssCadence: "10 minutes",
    searchCadence: "1 day",
    delay: 30,
    blockList: [],
};