<?php

declare(strict_types=1);

namespace App\OAuth\Application\Factory;

use App\Shared\Application\Factory\FrontendUrlFactory;
use InvalidArgumentException;

/**
 * Builds the frontend URL the browser lands on after a social link flow.
 *
 * It carries only the result code ("linked" or the stable error code of the
 * refusal) and the provider name, never a token or a provider account id.
 */
final readonly class SocialLinkRedirectUrlFactory
{
    public function __construct(
        private FrontendUrlFactory $frontendUrlFactory,
        private string $redirectPath,
    ) {
        if (preg_match('#^/(?!/)[^\s?\#]*\z#', $this->redirectPath) !== 1) {
            throw new InvalidArgumentException(
                'OAUTH_SOCIAL_LINK_REDIRECT_PATH must be an absolute path: no //, query or fragment'
            );
        }
    }

    public function create(string $provider, string $result): string
    {
        return $this->frontendUrlFactory->create($this->redirectPath, [
            'social_link' => $result,
            'provider' => $provider,
        ]);
    }
}
