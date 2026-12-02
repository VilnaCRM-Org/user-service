<?php

declare(strict_types=1);

namespace App\User\Application\Service;

use App\User\Application\DTO\RefreshTokenCommandResponse;
use App\User\Application\Factory\AccessTokenFactoryInterface;
use App\User\Application\Factory\AuthTokenFactoryInterface;
use App\User\Domain\Entity\AuthRefreshToken;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\AuthRefreshTokenRepositoryInterface;
use App\User\Infrastructure\Publisher\RefreshTokenPublisherInterface;
use DateTimeImmutable;

final readonly class RefreshTokenIssuer
{
    public function __construct(
        private AuthRefreshTokenRepositoryInterface $refreshTokenRepository,
        private AccessTokenFactoryInterface $accessTokenFactory,
        private AuthTokenFactoryInterface $authTokenFactory,
        private RefreshTokenPublisherInterface $publisher,
    ) {
    }

    /**
     * Inserts the new token first, then supersedes every other active token of
     * the session. The last supersede to run leaves only its own token active
     * and any token inserted before it is superseded, so at most one active
     * token remains once every overlapping issuance has finished its
     * supersede (two are briefly active in between). Under true
     * concurrency both may end up superseded, which fails closed (theft
     * detection on the next refresh) rather than forking the session.
     */
    public function issueRotatedTokens(
        User $user,
        AuthSession $session
    ): RefreshTokenCommandResponse {
        $issuedAt = new DateTimeImmutable();

        $newRefreshPlain = $this->storeSoleActiveToken($session, $issuedAt);

        $accessToken = $this->accessTokenFactory->create(
            $this->authTokenFactory->buildJwtPayload(
                $user,
                $session->getId(),
                $issuedAt
            )
        );

        $this->publisher->publishTokenRotated(
            $session->getId(),
            $user->getId()
        );

        return new RefreshTokenCommandResponse($accessToken, $newRefreshPlain);
    }

    private function storeSoleActiveToken(
        AuthSession $session,
        DateTimeImmutable $issuedAt
    ): string {
        $plainToken = $this->authTokenFactory->generateOpaqueToken();
        $newToken = $this->createRefreshToken($session, $plainToken, $issuedAt);
        $this->refreshTokenRepository->save($newToken);
        $this->refreshTokenRepository->supersedeActiveBySessionId(
            $session->getId(),
            $newToken->getId(),
            $issuedAt
        );

        return $plainToken;
    }

    private function createRefreshToken(
        AuthSession $session,
        string $plainToken,
        DateTimeImmutable $issuedAt
    ): AuthRefreshToken {
        return $this->authTokenFactory->createRefreshToken(
            $session->getId(),
            $plainToken,
            $issuedAt
        );
    }
}
