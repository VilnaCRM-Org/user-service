<?php

declare(strict_types=1);

namespace App\OAuth\Application\Command;

use App\OAuth\Application\DTO\InitiateOAuthResponse;
use App\Shared\Domain\Bus\Command\CommandInterface;
use InvalidArgumentException;

/**
 * `$linkUserId` and `$linkSessionId` are set together (a link flow) or not at
 * all (a sign-in flow).
 *
 * @psalm-api
 */
final class InitiateOAuthCommand implements CommandInterface
{
    private InitiateOAuthResponse $response;

    public function __construct(
        public readonly string $provider,
        public readonly string $redirectUri,
        public readonly ?string $linkUserId = null,
        public readonly ?string $linkSessionId = null,
    ) {
        if (($linkUserId === null) !== ($linkSessionId === null)) {
            throw new InvalidArgumentException(
                'A link flow records both the user and the session that started it.'
            );
        }
    }

    public function getResponse(): InitiateOAuthResponse
    {
        return $this->response;
    }

    public function setResponse(InitiateOAuthResponse $response): void
    {
        $this->response = $response;
    }
}
