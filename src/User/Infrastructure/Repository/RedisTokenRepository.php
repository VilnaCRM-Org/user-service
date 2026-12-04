<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Repository;

use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Entity\ConfirmationTokenInterface;
use App\User\Domain\Repository\TokenRepositoryInterface;
use DateTimeImmutable;
use Symfony\Component\Serializer\Encoder\JsonDecode;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\SerializerInterface;
use Symfony\Contracts\Cache\CacheInterface;

/**
 * Stores confirmation tokens in Redis, never in clear text.
 *
 * Only the SHA-256 digest of a token is used in the keys and written in the
 * stored document; the plaintext token exists in memory only, to build the
 * confirmation link. The document is built from an explicit list of fields,
 * so a field added to the entity later cannot leak into Redis by accident.
 */
final readonly class RedisTokenRepository implements TokenRepositoryInterface
{
    private const REDIS_KEY_PREFIX = 'token-';
    private const TOKEN_VALUE_PREFIX = 'tokenValue-';
    private const USER_ID_PREFIX = 'userID-';

    private const EXPIRES_AFTER_IN_SECONDS = 86400; // 24 hours

    public function __construct(
        private CacheInterface $redisAdapter,
        private SerializerInterface $serializer
    ) {
    }

    /**
     * Keeps at most one live token per user: when the user already holds a
     * token with a different digest, the lookup key of that old token is
     * removed, so a replaced (rotated) token can no longer confirm the user.
     *
     * @param ConfirmationToken $token
     */
    #[\Override]
    public function save(object $token): void
    {
        $this->deleteSupersededTokenValue($token);

        $document = $this->encode($token);
        $this->storeDocument(
            $this->buildKey(self::TOKEN_VALUE_PREFIX, $token->getTokenValue()),
            $document
        );
        $this->storeDocument(
            $this->buildKey(self::USER_ID_PREFIX, $token->getUserID()),
            $document
        );
    }

    /**
     * @param string $tokenValue plaintext token as received from the client
     */
    #[\Override]
    public function find(string $tokenValue): ?ConfirmationTokenInterface
    {
        // Hash mirrors ConfirmationTokenFactory::createFromPlainToken(); kept
        // inline because the project's PHPMD cleancode ruleset forbids static
        // access here. The tests pin both sides to the same algorithm.
        $token = $this->findByHash(hash('sha256', $tokenValue));

        return $this->isCurrentTokenOfUser($token) ? $token : null;
    }

    #[\Override]
    public function findByHash(string $tokenHash): ?ConfirmationTokenInterface
    {
        return $this->getFromCache(
            $this->buildKey(self::TOKEN_VALUE_PREFIX, $tokenHash)
        );
    }

    #[\Override]
    public function findByUserId(string $userID): ?ConfirmationTokenInterface
    {
        return $this->getFromCache(
            $this->buildKey(self::USER_ID_PREFIX, $userID)
        );
    }

    /**
     * @param ConfirmationToken $token
     */
    #[\Override]
    public function delete(object $token): void
    {
        $this->redisAdapter->delete(
            $this->buildKey(self::TOKEN_VALUE_PREFIX, $token->getTokenValue())
        );
        $this->redisAdapter->delete(
            $this->buildKey(self::USER_ID_PREFIX, $token->getUserID())
        );
    }

    /**
     * The user-ID key always names the token saved last, so a digest that is
     * no longer the user's current token (for example one left behind by two
     * concurrent resends) can never confirm the user.
     */
    private function isCurrentTokenOfUser(
        ?ConfirmationTokenInterface $token
    ): bool {
        if ($token === null) {
            return false;
        }

        $current = $this->findByUserId($token->getUserID());

        return $current?->getTokenValue() === $token->getTokenValue();
    }

    private function deleteSupersededTokenValue(ConfirmationToken $token): void
    {
        $existing = $this->findByUserId($token->getUserID());

        if ($existing === null) {
            return;
        }

        // Re-saving the same token removes its key here and writes it again
        // right after, so the delete needs no extra branch.
        $this->redisAdapter->delete(
            $this->buildKey(self::TOKEN_VALUE_PREFIX, $existing->getTokenValue())
        );
    }

    private function getFromCache(string $key): ?ConfirmationToken
    {
        $document = $this->redisAdapter->getItem($key)->get();

        return is_string($document) ? $this->decode($document) : null;
    }

    private function encode(ConfirmationToken $token): string
    {
        return $this->serializer->encode([
            'tokenValue' => $token->getTokenValue(),
            'userID' => $token->getUserID(),
            'timesSent' => $token->getTimesSent(),
            'allowedToSendAfter' => $token->getAllowedToSendAfter()
                ->format(DATE_ATOM),
        ], JsonEncoder::FORMAT);
    }

    private function decode(string $document): ConfirmationToken
    {
        /**
         * @var array{
         *     tokenValue: string,
         *     userID: string,
         *     timesSent: int,
         *     allowedToSendAfter: string
         * } $data
         */
        $data = $this->serializer->decode(
            $document,
            JsonEncoder::FORMAT,
            [JsonDecode::ASSOCIATIVE => true]
        );

        $token = new ConfirmationToken($data['tokenValue'], $data['userID']);
        $token->setTimesSent($data['timesSent']);
        $token->setAllowedToSendAfter(
            new DateTimeImmutable($data['allowedToSendAfter'])
        );

        return $token;
    }

    private function storeDocument(string $key, string $document): void
    {
        $cacheItem = $this->redisAdapter->getItem($key);
        $cacheItem->set($document);
        $cacheItem->expiresAfter(self::EXPIRES_AFTER_IN_SECONDS);
        $this->redisAdapter->save($cacheItem);
    }

    private function buildKey(string $prefix, string $identifier): string
    {
        return self::REDIS_KEY_PREFIX . $prefix . $identifier;
    }
}
