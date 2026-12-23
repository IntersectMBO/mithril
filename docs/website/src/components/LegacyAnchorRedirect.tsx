import { FC, useEffect } from "react";
import { useHistory, useLocation } from "@docusaurus/router";

type LegacyAnchorRedirectProps = {
  // Former anchors of the page (without `#`), mapped to their new location relative to the page,
  // for example `{ "set-up-the-service": "setup#set-up-the-service" }`
  anchors: Record<string, string>;
};

// Sends a link to an anchor of a former version of the page to the new location of its section
const LegacyAnchorRedirect: FC<LegacyAnchorRedirectProps> = ({ anchors }) => {
  const { pathname, hash } = useLocation();
  const history = useHistory();

  useEffect(() => {
    const target = anchors[hash.replace(/^#/, "")];
    if (target) {
      history.replace(`${pathname.replace(/\/?$/, "/")}${target}`);
    }
  }, [anchors, hash, history, pathname]);

  return null;
};

export default LegacyAnchorRedirect;
