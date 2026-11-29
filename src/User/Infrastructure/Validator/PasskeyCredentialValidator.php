<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Validator;

use App\User\Application\DTO\VerifiedPasskeyCredential;
use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Domain\Entity\PasskeyChallenge;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use App\User\Infrastructure\Factory\PasskeyVerifiedCredentialFactory;
use Exception;
use LogicException;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;

/**
 * @psalm-api
 */
final class PasskeyCredentialValidator implements PasskeyCredentialValidatorInterface
{
    public function __construct(
        private readonly PasskeyJsonConverterInterface $jsonConverter,
        private readonly PasskeyEncodingTransformer $encoding,
        private readonly PasskeyAttestationCredentialRecordValidator $attestationValidator,
        private readonly PasskeyAssertionCredentialRecordValidator $assertionValidator,
        private readonly PasskeyVerifiedCredentialFactory $verifiedCredentialFactory
    ) {
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    #[\Override]
    public function extractCredentialId(array $credential): string
    {
        try {
            return $this->encoding->encode(
                $this->jsonConverter->decodeCredential($credential)->rawId
            );
        } catch (Exception $exception) {
            throw new BadRequestHttpException('Invalid passkey credential payload.', $exception);
        }
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    #[\Override]
    public function verifyAttestation(
        PasskeyChallenge $challenge,
        array $credential
    ): VerifiedPasskeyCredential {
        return $this->verifyCredential(
            fn (): VerifiedPasskeyCredential => $this->verifiedCredentialFactory->create(
                $this->attestationValidator->verify($challenge, $credential)
            )
        );
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    #[\Override]
    public function verifyAssertion(
        PasskeyChallenge $challenge,
        array $credential,
        PasskeyCredential $storedCredential
    ): VerifiedPasskeyCredential {
        return $this->verifyCredential(
            fn (): VerifiedPasskeyCredential => $this->verifiedCredentialFactory->create(
                $this->assertionValidator->verify($challenge, $storedCredential, $credential)
            )
        );
    }

    /**
     * @param callable(): VerifiedPasskeyCredential $verification
     */
    private function verifyCredential(callable $verification): VerifiedPasskeyCredential
    {
        try {
            return $verification();
        } catch (BadRequestHttpException $exception) {
            throw $exception;
        } catch (LogicException $exception) {
            throw $exception;
        } catch (Exception $exception) {
            throw new UnauthorizedHttpException(
                'Bearer',
                'Invalid passkey credential.',
                $exception
            );
        }
    }
}
