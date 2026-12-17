<?php

declare(strict_types=1);

namespace App\OAuth\Application\Factory;

use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\Command\HandleOAuthCallbackDeniedCommand;
use Symfony\Component\HttpFoundation\Request;

/**
 * Builds the command of a provider callback: the denied command when the user
 * refused the consent screen, the regular callback command otherwise.
 */
final readonly class OAuthCallbackCommandFactory
{
    private const ACCESS_DENIED = 'access_denied';

    public function create(
        string $provider,
        Request $request,
    ): HandleOAuthCallbackCommand|HandleOAuthCallbackDeniedCommand {
        $state = $request->query->getString('state');
        $flowBindingToken = $request->cookies->getString(
            OAuthFlowCookieFactory::COOKIE_NAME
        );

        if ($this->isProviderDenial($request)) {
            return new HandleOAuthCallbackDeniedCommand(
                $provider,
                $state,
                $flowBindingToken,
            );
        }

        return new HandleOAuthCallbackCommand(
            $provider,
            $request->query->getString('code'),
            $state,
            $flowBindingToken,
            $request->getClientIp() ?? '0.0.0.0',
            $request->headers->get('User-Agent', ''),
        );
    }

    /**
     * The provider sends `?error=access_denied` and no code when the user
     * refuses the consent screen. Any other `error` (`server_error`,
     * `invalid_scope`, ...) is not a cancellation: the callback is rejected as
     * missing parameters.
     */
    public function isProviderDenial(Request $request): bool
    {
        return $request->query->getString('code') === ''
            && $request->query->getString('error') === self::ACCESS_DENIED;
    }
}
