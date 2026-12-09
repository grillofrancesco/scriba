// Typed references to the Convex functions in ../../convex. Only the *types*
// come from the backend folder; at runtime `anyApi` builds the references,
// so Metro never has to bundle files outside apps/mobile.
import { anyApi } from "convex/server";
import type { api as BackendApi } from "../../../convex/_generated/api";

export const api = anyApi as unknown as typeof BackendApi;
