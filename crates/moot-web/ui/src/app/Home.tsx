import { Navigate, useLocation } from "react-router";
import { lastConversation } from "@/features/conversation/channels";
import { useBoot } from "./boot";

/** `/` in a wide window: the conversation that was open last. On a phone it is the sidebar, and `Shell` shows that. */
export const Home = () => <Navigate to={`/c/${lastConversation(useBoot()) ?? "general"}`} replace state={useLocation().state} />;
