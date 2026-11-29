<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Validator;

use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use App\User\Infrastructure\Factory\PasskeyWebauthnFactoryInterface;
use App\User\Infrastructure\Resolver\PasskeyCredentialResponseResolver;
use LogicException;

/**
 * @psalm-api
 */
final readonly class PasskeyAssertionCredentialRecordValidator
{
    public function __construct(
        private PasskeyJsonConverterInterface $jsonConverter,
        private PasskeyWebauthnFactoryInterface $webauthnFactory,
        private PasskeyConfiguration $configuration,
        private PasskeyCredentialResponseResolver $responseResolver
    ) {
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    public function verify(
        PasskeyChallenge $challenge,
        PasskeyCredential $storedCredential,
        array $credential
    ): object {
        $publicKeyCredential = $this->jsonConverter->decodeCredential($credential);

        return $this->verifyResponse(
            $challenge,
            $storedCredential,
            $this->responseResolver->resolveAssertion($publicKeyCredential)
        );
    }

    private function verifyResponse(
        PasskeyChallenge $challenge,
        PasskeyCredential $storedCredential,
        object $response
    ): object {
        $check = [$this->webauthnFactory->createAssertionValidator(), 'check'];
        if (!is_callable($check)) {
            throw new LogicException('Passkey assertion validator is invalid.');
        }

        $credentialRecord = $check(
            $this->jsonConverter->decodeCredentialRecord(
                $storedCredential->getCredentialRecord()
            ),
            $response,
            $this->jsonConverter->decodeRequestOptions($challenge->getOptions()),
            $this->configuration->getRpId(),
            $challenge->getUserId()
        );
        if (!is_object($credentialRecord)) {
            throw new LogicException('Passkey assertion validator returned invalid record.');
        }

        return $credentialRecord;
    }
}
