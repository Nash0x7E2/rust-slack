import React from "react";
import { Composition, Still } from "remotion";
import { FastSlackLaunch } from "./FastSlackLaunch";
import { FastSlackThumbnail } from "./FastSlackThumbnail";
import { GitHubSocialCover } from "./GitHubSocialCover";
import { SlackApiDemo30s } from "./SlackApiDemo30s";

export const RemotionRoot: React.FC = () => {
  return (
    <>
      <Composition
        id="SlackApiDemo30s"
        component={SlackApiDemo30s}
        durationInFrames={1800} // Exact 30.00s @ 60fps for X & LinkedIn
        fps={60}
        width={1920}
        height={1080}
      />
      <Composition
        id="FastSlackLaunch"
        component={FastSlackLaunch}
        durationInFrames={1530} // 25.50s @ 60fps
        fps={60}
        width={3840} // True 4K UHD!
        height={2160}
      />
      <Still
        id="FastSlackThumbnail"
        component={FastSlackThumbnail}
        width={3840}
        height={2160}
      />
      <Still
        id="GitHubSocialCover"
        component={GitHubSocialCover}
        width={1280}
        height={640}
      />
    </>
  );
};
