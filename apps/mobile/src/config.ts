// Convex deployment the app talks to. Prod by default; to use dev, start
// Expo with EXPO_PUBLIC_CONVEX_URL=https://agreeable-jay-280.eu-west-1.convex.cloud
// (the .convex.site address is derived from it).

const PROD_CONVEX_URL = "https://ceaseless-guineapig-532.eu-west-1.convex.cloud";

export const CONVEX_URL = (process.env.EXPO_PUBLIC_CONVEX_URL || PROD_CONVEX_URL).replace(/\/+$/, "");

export const CONVEX_SITE_URL = (
  process.env.EXPO_PUBLIC_CONVEX_SITE_URL || CONVEX_URL.replace(/\.convex\.cloud$/, ".convex.site")
).replace(/\/+$/, "");
