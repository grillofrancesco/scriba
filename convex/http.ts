import { httpRouter } from "convex/server";
import { authComponent, createAuth } from "./auth";
import { signInPage } from "./signIn";

const http = httpRouter();

authComponent.registerRoutes(http, createAuth);

// Hosted sign-in page for every client (desktop, website, later Android).
http.route({ path: "/sign-in", method: "GET", handler: signInPage });

export default http;
